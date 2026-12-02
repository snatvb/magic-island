use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use chrono::{DateTime, Utc};
use rusqlite::{Connection, OpenFlags, params};

use agent_island_core::opencode::{OpenCodeAnswer, OpenCodeSessionRow, parse_answer};

const SESSIONS_SINCE: &str = "select id, parent_id, directory, title, time_busy, time_idle, time_updated from session_v2 where time_updated >= ?1";
const SESSIONS_AFTER: &str = "select id, parent_id, directory, title, time_busy, time_idle, time_updated from session_v2 where time_updated > ?1";
const ANSWERS_SINCE: &str = "select id, session_id, time_created, time_updated, data from session_message where time_created >= ?1 and type = 'assistant'";
const ANSWERS_AFTER: &str = "select id, session_id, time_created, time_updated, data from session_message where time_created >= ?1 and type = 'assistant' and time_updated > ?2";
const BUSY_TIMEOUT: Duration = Duration::from_secs(1);
const ABANDONED_AFTER_MS: i64 = 60 * 60 * 1000;

#[derive(Debug, Default, PartialEq)]
pub struct OpenCodeRows {
    pub sessions: Vec<OpenCodeSessionRow>,
    pub answers: Vec<OpenCodeAnswer>,
}

struct FetchedAnswer {
    identity: (String, String),
    created: i64,
    updated: i64,
    completed: bool,
    answer: Option<OpenCodeAnswer>,
}

pub struct OpenCodeReader {
    connection: Connection,
    week_read: bool,
    week_from: i64,
    session_updated: Option<i64>,
    answer_updated: Option<i64>,
    newest_created: Option<i64>,
    streaming: BTreeMap<(String, String), i64>,
}

impl OpenCodeReader {
    pub fn open(path: &Path) -> rusqlite::Result<OpenCodeReader> {
        let connection = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        connection.busy_timeout(BUSY_TIMEOUT)?;
        Ok(OpenCodeReader {
            connection,
            week_read: false,
            week_from: 0,
            session_updated: None,
            answer_updated: None,
            newest_created: None,
            streaming: BTreeMap::new(),
        })
    }

    pub fn read_week(&mut self, week_start: DateTime<Utc>) -> rusqlite::Result<OpenCodeRows> {
        let from = week_start.timestamp_millis();
        let sessions = self.read_sessions(SESSIONS_SINCE, from)?;
        let answers = self.read_answers(ANSWERS_SINCE, from, None)?;
        self.week_read = true;
        self.week_from = from;
        Ok(OpenCodeRows { sessions, answers })
    }

    pub fn read_new(&mut self) -> rusqlite::Result<OpenCodeRows> {
        if !self.week_read {
            return Ok(OpenCodeRows::default());
        }
        let sessions =
            self.read_sessions(SESSIONS_AFTER, self.session_updated.unwrap_or_default())?;
        let answers = self.read_answers(
            ANSWERS_AFTER,
            self.floor(),
            Some(self.answer_updated.unwrap_or_default()),
        )?;
        Ok(OpenCodeRows { sessions, answers })
    }

    fn read_sessions(&mut self, sql: &str, from: i64) -> rusqlite::Result<Vec<OpenCodeSessionRow>> {
        let mut statement = self.connection.prepare(sql)?;
        let mut rows = Vec::new();
        for fetched in statement.query_map(params![from], Self::session_from_row)? {
            let (row, updated) = fetched?;
            if let Some(updated) = updated {
                self.session_updated = Some(self.session_updated.unwrap_or(updated).max(updated));
            }
            if let Some(row) = row {
                rows.push(row);
            }
        }
        Ok(rows)
    }

    fn session_from_row(
        row: &rusqlite::Row<'_>,
    ) -> rusqlite::Result<(Option<OpenCodeSessionRow>, Option<i64>)> {
        let updated = row.get::<_, Option<i64>>(6)?;
        let Some(id) = row.get::<_, Option<String>>(0)? else {
            return Ok((None, updated));
        };
        Ok((
            Some(OpenCodeSessionRow {
                id,
                parent_id: row.get(1)?,
                directory: row.get(2)?,
                title: row.get(3)?,
                busy: row
                    .get::<_, Option<i64>>(4)?
                    .and_then(DateTime::from_timestamp_millis),
                idle: row
                    .get::<_, Option<i64>>(5)?
                    .and_then(DateTime::from_timestamp_millis),
            }),
            updated,
        ))
    }

    fn read_answers(
        &mut self,
        sql: &str,
        from: i64,
        updated_after: Option<i64>,
    ) -> rusqlite::Result<Vec<OpenCodeAnswer>> {
        let mut statement = self.connection.prepare(sql)?;
        let fetched = match updated_after {
            Some(after) => statement.query_map(params![from, after], Self::answer_from_row)?,
            None => statement.query_map(params![from], Self::answer_from_row)?,
        };
        let mut answers = Vec::new();
        for item in fetched {
            let Some(item) = item? else {
                continue;
            };
            self.answer_updated = Some(
                self.answer_updated
                    .unwrap_or(item.updated)
                    .max(item.updated),
            );
            self.newest_created = Some(
                self.newest_created
                    .unwrap_or(item.created)
                    .max(item.created),
            );
            if item.completed {
                self.streaming.remove(&item.identity);
            } else {
                self.streaming.insert(item.identity, item.created);
            }
            if let Some(answer) = item.answer {
                answers.push(answer);
            }
        }
        forget_abandoned(&mut self.streaming, self.newest_created);
        Ok(answers)
    }

    fn answer_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Option<FetchedAnswer>> {
        let id = row.get::<_, Option<String>>(0)?;
        let session_id = row.get::<_, Option<String>>(1)?;
        let created = row.get::<_, Option<i64>>(2)?;
        let updated = row.get::<_, Option<i64>>(3)?;
        let data = row.get::<_, Option<String>>(4)?;
        let (Some(id), Some(session_id), Some(created), Some(updated)) =
            (id, session_id, created, updated)
        else {
            return Ok(None);
        };
        let answer = data
            .as_deref()
            .and_then(|data| parse_answer(&session_id, &id, data));
        let completed = answer
            .as_ref()
            .is_some_and(|answer| answer.completed.is_some())
            || answer.is_none();
        Ok(Some(FetchedAnswer {
            identity: (session_id, id),
            created,
            updated,
            completed,
            answer,
        }))
    }

    fn floor(&self) -> i64 {
        let streaming = self.streaming.values().copied().min();
        streaming.or(self.newest_created).unwrap_or(self.week_from)
    }
}

fn forget_abandoned(streaming: &mut BTreeMap<(String, String), i64>, newest: Option<i64>) {
    if let Some(newest) = newest {
        streaming.retain(|_, created| *created >= newest - ABANDONED_AFTER_MS);
    }
}

pub fn is_opencode_change(event: &notify::Event, db: &Path) -> bool {
    if !matches!(
        event.kind,
        notify::EventKind::Any | notify::EventKind::Create(_) | notify::EventKind::Modify(_)
    ) {
        return false;
    }
    let (Some(name), Some(folder)) = (db.file_name(), db.parent()) else {
        return false;
    };
    let name = name.to_string_lossy().to_lowercase();
    let wal = format!("{name}-wal");
    let folder = folder.to_string_lossy().to_lowercase();
    event.paths.iter().any(|path| {
        path.parent()
            .is_some_and(|parent| parent.to_string_lossy().to_lowercase() == folder)
            && path.file_name().is_some_and(|file| {
                let file = file.to_string_lossy().to_lowercase();
                file == name || file == wal
            })
    })
}

#[cfg(test)]
pub(crate) mod fixtures {
    use rusqlite::{Connection, params};
    use std::path::Path;

    pub(crate) fn create_fixture_db(path: &Path, with_account: bool) -> Connection {
        let connection = Connection::open(path).expect("the fixture database opens");
        connection
            .execute_batch(
                "pragma journal_mode = wal;
                 create table session_v2 (
                     id text primary key,
                     parent_id text,
                     directory text,
                     title text,
                     time_busy integer,
                     time_idle integer,
                     time_updated integer
                 );
                 create table session_message (
                     id text primary key,
                     session_id text,
                     type text,
                     time_created integer,
                     time_updated integer,
                     data text
                 );
                 create index session_message_time_created on session_message (time_created);",
            )
            .expect("the fixture tables exist");
        if with_account {
            connection
                .execute_batch(
                    "create table account (token text);
                     insert into account values ('a token the reader must never read');",
                )
                .expect("the token table exists");
        }
        connection
    }

    pub(crate) fn insert_session(
        db: &Connection,
        id: &str,
        busy: i64,
        idle: Option<i64>,
        updated: i64,
    ) {
        db.execute(
            "insert into session_v2 (id, parent_id, directory, title, time_busy, time_idle, time_updated)
             values (?1, null, 'J:\\proj\\demo', 'Fix the build', ?2, ?3, ?4)",
            params![id, busy, idle, updated],
        )
        .expect("the session row inserts");
    }

    pub(crate) fn insert_answer(
        db: &Connection,
        id: &str,
        session_id: &str,
        kind: &str,
        created: i64,
        updated: i64,
        data: &str,
    ) {
        db.execute(
            "insert into session_message (id, session_id, type, time_created, time_updated, data)
             values (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, session_id, kind, created, updated, data],
        )
        .expect("the answer row inserts");
    }

    pub(crate) fn answer_data(
        created: i64,
        completed: Option<i64>,
        model: &str,
        input: u64,
        output: u64,
    ) -> String {
        match completed {
            Some(completed) => format!(
                r#"{{"time":{{"created":{created},"completed":{completed}}},"model":{{"id":"{model}","providerID":"claude"}},"tokens":{{"input":{input},"output":{output}}}}}"#
            ),
            None => format!(
                r#"{{"time":{{"created":{created}}},"model":{{"id":"{model}","providerID":"claude"}},"tokens":{{"input":{input},"output":{output}}}}}"#
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::{answer_data, create_fixture_db, insert_answer, insert_session};
    use super::{OpenCodeReader, OpenCodeRows, is_opencode_change};
    use agent_island_core::opencode::{OpenCodeAnswer, OpenCodeSessionRow};
    use agent_island_core::pricing::TokenUsage;
    use chrono::{DateTime, Utc};
    use rusqlite::{Connection, params};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(name: &str) -> TempDir {
            let path = std::env::temp_dir().join(format!(
                "agent-island-oc-source-{name}-{}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            TempDir { path }
        }

        fn db(&self, name: &str) -> PathBuf {
            self.path.join(format!("{name}.db"))
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn utc(instant: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(instant)
            .expect("valid timestamp")
            .with_timezone(&Utc)
    }

    fn ms(instant: &str) -> i64 {
        utc(instant).timestamp_millis()
    }

    fn week_start() -> DateTime<Utc> {
        utc("2026-11-23T00:00:00Z")
    }

    fn session_row(
        id: &str,
        directory: &str,
        title: &str,
        busy: Option<&str>,
        idle: Option<&str>,
    ) -> OpenCodeSessionRow {
        OpenCodeSessionRow {
            id: id.to_string(),
            parent_id: None,
            directory: Some(directory.to_string()),
            title: Some(title.to_string()),
            busy: busy.map(utc),
            idle: idle.map(utc),
        }
    }

    fn answer(
        session_id: &str,
        message_id: &str,
        at: &str,
        completed: Option<&str>,
        model: &str,
        input: u64,
    ) -> OpenCodeAnswer {
        OpenCodeAnswer {
            session_id: session_id.to_string(),
            message_id: message_id.to_string(),
            at: utc(at),
            completed: completed.map(utc),
            model: model.to_string(),
            usage: TokenUsage {
                input,
                output: 0,
                cache_read: 0,
                cache_write_5m: 0,
                cache_write_1h: 0,
            },
            reported_cost: 0.0,
        }
    }

    fn notify_event(kind: notify::EventKind, paths: &[&str]) -> notify::Event {
        let mut event = notify::Event::new(kind);
        for path in paths {
            event = event.add_path(PathBuf::from(path));
        }
        event
    }

    #[test]
    fn read_week_returns_the_week_sessions_and_parsed_answers() {
        let dir = TempDir::new("read-week");
        let db = dir.db("opencode");
        let connection = create_fixture_db(&db, true);
        insert_session(
            &connection,
            "s1",
            ms("2026-11-25T10:00:00Z"),
            None,
            ms("2026-11-25T10:05:00Z"),
        );
        insert_session(
            &connection,
            "s0",
            ms("2026-11-20T10:00:00Z"),
            None,
            ms("2026-11-20T10:05:00Z"),
        );
        insert_answer(
            &connection,
            "m1",
            "s1",
            "assistant",
            ms("2026-11-25T10:00:00Z"),
            ms("2026-11-25T10:01:00Z"),
            &answer_data(
                ms("2026-11-25T10:00:00Z"),
                Some(ms("2026-11-25T10:01:00Z")),
                "claude-opus-5-5",
                1_000_000,
                0,
            ),
        );
        insert_answer(
            &connection,
            "m0",
            "s1",
            "assistant",
            ms("2026-11-20T10:00:00Z"),
            ms("2026-11-20T10:01:00Z"),
            &answer_data(
                ms("2026-11-20T10:00:00Z"),
                Some(ms("2026-11-20T10:01:00Z")),
                "claude-opus-5-5",
                1,
                0,
            ),
        );
        insert_answer(
            &connection,
            "m2",
            "s1",
            "user",
            ms("2026-11-25T10:02:00Z"),
            ms("2026-11-25T10:02:00Z"),
            &answer_data(ms("2026-11-25T10:02:00Z"), None, "claude-opus-5-5", 1, 0),
        );
        insert_answer(
            &connection,
            "m3",
            "s1",
            "assistant",
            ms("2026-11-25T10:03:00Z"),
            ms("2026-11-25T10:03:00Z"),
            "{ broken json",
        );
        drop(connection);

        let mut reader = OpenCodeReader::open(&db).expect("the fixture opens read-only");
        let rows = reader.read_week(week_start()).expect("the week reads");

        assert_eq!(
            rows.sessions,
            vec![session_row(
                "s1",
                "J:\\proj\\demo",
                "Fix the build",
                Some("2026-11-25T10:00:00Z"),
                None,
            )]
        );
        assert_eq!(
            rows.answers,
            vec![answer(
                "s1",
                "m1",
                "2026-11-25T10:00:00Z",
                Some("2026-11-25T10:01:00Z"),
                "claude/claude-opus-5-5",
                1_000_000,
            )]
        );
    }

    #[test]
    fn read_new_reads_nothing_before_the_first_week_read() {
        let dir = TempDir::new("new-before-week");
        let db = dir.db("opencode");
        let connection = create_fixture_db(&db, true);
        insert_session(
            &connection,
            "s1",
            ms("2026-11-25T10:00:00Z"),
            None,
            ms("2026-11-25T10:05:00Z"),
        );
        insert_answer(
            &connection,
            "m1",
            "s1",
            "assistant",
            ms("2026-11-25T10:00:00Z"),
            ms("2026-11-25T10:01:00Z"),
            &answer_data(
                ms("2026-11-25T10:00:00Z"),
                Some(ms("2026-11-25T10:01:00Z")),
                "claude-opus-5-5",
                1,
                0,
            ),
        );
        drop(connection);

        let mut reader = OpenCodeReader::open(&db).expect("the fixture opens");
        assert_eq!(
            reader.read_new().expect("nothing to read"),
            OpenCodeRows::default()
        );

        let rows = reader.read_week(week_start()).expect("the week reads");
        assert_eq!(rows.sessions.len(), 1);
        assert_eq!(rows.answers.len(), 1);
    }

    #[test]
    fn read_new_after_an_insert_returns_only_the_new_answer() {
        let dir = TempDir::new("new-insert");
        let db = dir.db("opencode");
        let connection = create_fixture_db(&db, true);
        insert_session(
            &connection,
            "s1",
            ms("2026-11-25T10:00:00Z"),
            None,
            ms("2026-11-25T10:05:00Z"),
        );
        insert_answer(
            &connection,
            "m1",
            "s1",
            "assistant",
            ms("2026-11-25T10:00:00Z"),
            ms("2026-11-25T10:01:00Z"),
            &answer_data(
                ms("2026-11-25T10:00:00Z"),
                Some(ms("2026-11-25T10:01:00Z")),
                "claude-opus-5-5",
                1,
                0,
            ),
        );

        let mut reader = OpenCodeReader::open(&db).expect("the fixture opens");
        reader.read_week(week_start()).expect("the week reads");

        insert_answer(
            &connection,
            "m2",
            "s1",
            "assistant",
            ms("2026-11-25T10:10:00Z"),
            ms("2026-11-25T10:11:00Z"),
            &answer_data(
                ms("2026-11-25T10:10:00Z"),
                Some(ms("2026-11-25T10:11:00Z")),
                "claude-opus-5-5",
                1,
                0,
            ),
        );
        let rows = reader.read_new().expect("the new answer reads");

        assert_eq!(
            rows,
            OpenCodeRows {
                sessions: Vec::new(),
                answers: vec![answer(
                    "s1",
                    "m2",
                    "2026-11-25T10:10:00Z",
                    Some("2026-11-25T10:11:00Z"),
                    "claude/claude-opus-5-5",
                    1,
                )],
            }
        );
    }

    #[test]
    fn read_new_returns_a_streaming_answer_again_once_it_is_completed() {
        let dir = TempDir::new("new-streaming");
        let db = dir.db("opencode");
        let connection = create_fixture_db(&db, true);
        insert_session(
            &connection,
            "s1",
            ms("2026-11-25T10:00:00Z"),
            None,
            ms("2026-11-25T10:05:00Z"),
        );
        insert_answer(
            &connection,
            "m1",
            "s1",
            "assistant",
            ms("2026-11-25T10:00:00Z"),
            ms("2026-11-25T10:00:30Z"),
            &answer_data(ms("2026-11-25T10:00:00Z"), None, "claude-opus-5-5", 5, 0),
        );

        let mut reader = OpenCodeReader::open(&db).expect("the fixture opens");
        reader.read_week(week_start()).expect("the week reads");

        connection
            .execute(
                "update session_message set data = ?1, time_updated = ?2 where id = 'm1'",
                params![
                    answer_data(
                        ms("2026-11-25T10:00:00Z"),
                        Some(ms("2026-11-25T10:01:00Z")),
                        "claude-opus-5-5",
                        5,
                        0
                    ),
                    ms("2026-11-25T10:01:00Z"),
                ],
            )
            .expect("the answer updates");
        let rows = reader.read_new().expect("the completed answer reads again");

        assert_eq!(
            rows.answers,
            vec![answer(
                "s1",
                "m1",
                "2026-11-25T10:00:00Z",
                Some("2026-11-25T10:01:00Z"),
                "claude/claude-opus-5-5",
                5,
            )]
        );
    }

    #[test]
    fn read_new_returns_a_session_whose_row_was_updated() {
        let dir = TempDir::new("new-session");
        let db = dir.db("opencode");
        let connection = create_fixture_db(&db, true);
        insert_session(
            &connection,
            "s1",
            ms("2026-11-25T10:00:00Z"),
            None,
            ms("2026-11-25T10:05:00Z"),
        );

        let mut reader = OpenCodeReader::open(&db).expect("the fixture opens");
        reader.read_week(week_start()).expect("the week reads");

        connection
            .execute(
                "update session_v2 set title = 'Renamed', time_updated = ?1 where id = 's1'",
                params![ms("2026-11-25T10:06:00Z")],
            )
            .expect("the session updates");
        let rows = reader.read_new().expect("the updated session reads again");

        assert_eq!(
            rows.sessions,
            vec![OpenCodeSessionRow {
                id: "s1".to_string(),
                parent_id: None,
                directory: Some("J:\\proj\\demo".to_string()),
                title: Some("Renamed".to_string()),
                busy: Some(utc("2026-11-25T10:00:00Z")),
                idle: None,
            }]
        );
    }

    #[test]
    fn read_new_with_nothing_changed_returns_empty_rows() {
        let dir = TempDir::new("new-unchanged");
        let db = dir.db("opencode");
        let connection = create_fixture_db(&db, true);
        insert_session(
            &connection,
            "s1",
            ms("2026-11-25T10:00:00Z"),
            None,
            ms("2026-11-25T10:05:00Z"),
        );
        insert_answer(
            &connection,
            "m1",
            "s1",
            "assistant",
            ms("2026-11-25T10:00:00Z"),
            ms("2026-11-25T10:01:00Z"),
            &answer_data(
                ms("2026-11-25T10:00:00Z"),
                Some(ms("2026-11-25T10:01:00Z")),
                "claude-opus-5-5",
                1,
                0,
            ),
        );
        drop(connection);

        let mut reader = OpenCodeReader::open(&db).expect("the fixture opens");
        reader.read_week(week_start()).expect("the week reads");
        assert_eq!(
            reader.read_new().expect("nothing changed"),
            OpenCodeRows::default()
        );
        assert_eq!(
            reader.read_new().expect("nothing changed"),
            OpenCodeRows::default()
        );
    }

    #[test]
    fn the_floor_rereads_a_slow_answer_that_completed_after_the_newest_one() {
        let dir = TempDir::new("floor");
        let db = dir.db("opencode");
        let connection = create_fixture_db(&db, true);
        insert_session(
            &connection,
            "s1",
            ms("2026-11-25T10:00:00Z"),
            None,
            ms("2026-11-25T10:40:00Z"),
        );
        insert_answer(
            &connection,
            "m-old",
            "s1",
            "assistant",
            ms("2026-11-25T10:00:00Z"),
            ms("2026-11-25T10:00:10Z"),
            &answer_data(ms("2026-11-25T10:00:00Z"), None, "claude-opus-5-5", 1, 0),
        );
        insert_answer(
            &connection,
            "m-new",
            "s1",
            "assistant",
            ms("2026-11-25T10:20:00Z"),
            ms("2026-11-25T10:20:30Z"),
            &answer_data(
                ms("2026-11-25T10:20:00Z"),
                Some(ms("2026-11-25T10:20:30Z")),
                "claude-opus-5-5",
                1,
                0,
            ),
        );

        let mut reader = OpenCodeReader::open(&db).expect("the fixture opens");
        reader.read_week(week_start()).expect("the week reads");

        insert_answer(
            &connection,
            "m-later",
            "s1",
            "assistant",
            ms("2026-11-25T10:30:00Z"),
            ms("2026-11-25T10:30:30Z"),
            &answer_data(
                ms("2026-11-25T10:30:00Z"),
                Some(ms("2026-11-25T10:30:30Z")),
                "claude-opus-5-5",
                1,
                0,
            ),
        );
        let middle = reader.read_new().expect("the later answer reads");
        assert_eq!(middle.answers.len(), 1);

        connection
            .execute(
                "update session_message set data = ?1, time_updated = ?2 where id = 'm-old'",
                params![
                    answer_data(
                        ms("2026-11-25T10:00:00Z"),
                        Some(ms("2026-11-25T10:40:00Z")),
                        "claude-opus-5-5",
                        1,
                        0
                    ),
                    ms("2026-11-25T10:40:00Z"),
                ],
            )
            .expect("the old answer completes");
        let rows = reader.read_new().expect("the old answer reads again");

        assert_eq!(
            rows.answers,
            vec![answer(
                "s1",
                "m-old",
                "2026-11-25T10:00:00Z",
                Some("2026-11-25T10:40:00Z"),
                "claude/claude-opus-5-5",
                1,
            )]
        );
    }

    #[test]
    fn completed_answers_are_not_remembered() {
        let dir = TempDir::new("remembered");
        let db = dir.db("opencode");
        let connection = create_fixture_db(&db, true);
        insert_session(
            &connection,
            "s1",
            ms("2026-11-25T10:00:00Z"),
            None,
            ms("2026-11-25T10:40:00Z"),
        );
        for minute in 0..30 {
            let at = ms(&format!("2026-11-25T10:{minute:02}:00Z"));
            insert_answer(
                &connection,
                &format!("m{minute}"),
                "s1",
                "assistant",
                at,
                at + 1000,
                &answer_data(at, Some(at + 1000), "claude-opus-5-5", 1, 0),
            );
        }
        let mut reader = OpenCodeReader::open(&db).expect("the fixture opens");
        reader.read_week(week_start()).expect("the week reads");
        assert!(reader.streaming.is_empty());
        assert_eq!(reader.floor(), ms("2026-11-25T10:29:00Z"));
    }

    #[test]
    fn an_answer_still_streaming_after_an_hour_no_longer_holds_the_floor() {
        let dir = TempDir::new("abandoned");
        let db = dir.db("opencode");
        let connection = create_fixture_db(&db, true);
        insert_session(
            &connection,
            "s1",
            ms("2026-11-25T08:00:00Z"),
            None,
            ms("2026-11-25T10:40:00Z"),
        );
        insert_answer(
            &connection,
            "m-dead",
            "s1",
            "assistant",
            ms("2026-11-25T08:00:00Z"),
            ms("2026-11-25T08:00:10Z"),
            &answer_data(ms("2026-11-25T08:00:00Z"), None, "claude-opus-5-5", 1, 0),
        );
        insert_answer(
            &connection,
            "m-live",
            "s1",
            "assistant",
            ms("2026-11-25T10:00:00Z"),
            ms("2026-11-25T10:00:30Z"),
            &answer_data(
                ms("2026-11-25T10:00:00Z"),
                Some(ms("2026-11-25T10:00:30Z")),
                "claude-opus-5-5",
                1,
                0,
            ),
        );
        let mut reader = OpenCodeReader::open(&db).expect("the fixture opens");
        reader.read_week(week_start()).expect("the week reads");
        assert!(reader.streaming.is_empty());
        assert_eq!(reader.floor(), ms("2026-11-25T10:00:00Z"));
    }

    #[test]
    fn the_reader_needs_no_account_table() {
        let dir = TempDir::new("no-account");
        let db = dir.db("opencode");
        let connection = create_fixture_db(&db, false);
        insert_session(
            &connection,
            "s1",
            ms("2026-11-25T10:00:00Z"),
            None,
            ms("2026-11-25T10:05:00Z"),
        );
        drop(connection);

        let mut reader = OpenCodeReader::open(&db).expect("the fixture opens");
        let rows = reader.read_week(week_start()).expect("the week reads");
        assert_eq!(rows.sessions.len(), 1);
    }

    #[test]
    fn a_write_transaction_neither_blocks_nor_hangs_the_week_read() {
        let dir = TempDir::new("busy");
        let db = dir.db("opencode");
        let connection = create_fixture_db(&db, true);
        drop(connection);

        let writer = Connection::open(&db).expect("the writer opens");
        writer
            .execute_batch(
                "begin immediate;
                 insert into session_v2 (id, time_updated) values ('s9', 1);",
            )
            .expect("the write transaction holds");
        let mut reader = OpenCodeReader::open(&db).expect("the fixture opens");

        let started = Instant::now();
        let outcome = reader.read_week(week_start());
        let elapsed = started.elapsed();

        assert!(
            elapsed < Duration::from_secs(2),
            "the read took {elapsed:?}"
        );
        let _ = outcome;
        writer.execute_batch("commit;").expect("the writer commits");
    }

    #[test]
    fn is_opencode_change_accepts_the_database_and_the_wal() {
        let db = Path::new("C:\\data\\opencode\\opencode.db");
        let database = notify_event(
            notify::EventKind::Modify(notify::event::ModifyKind::Any),
            &["C:\\data\\opencode\\opencode.db"],
        );
        assert!(is_opencode_change(&database, db));
        let wal = notify_event(
            notify::EventKind::Modify(notify::event::ModifyKind::Any),
            &["C:\\data\\opencode\\opencode.db-wal"],
        );
        assert!(is_opencode_change(&wal, db));
    }

    #[test]
    fn is_opencode_change_ignores_other_files_and_removed_events() {
        let db = Path::new("C:\\data\\opencode\\opencode.db");
        let other = notify_event(
            notify::EventKind::Modify(notify::event::ModifyKind::Any),
            &["C:\\data\\opencode\\settings.json"],
        );
        assert!(!is_opencode_change(&other, db));
        let shm = notify_event(
            notify::EventKind::Modify(notify::event::ModifyKind::Any),
            &["C:\\data\\opencode\\opencode.db-shm"],
        );
        assert!(!is_opencode_change(&shm, db));
        let removed = notify_event(
            notify::EventKind::Remove(notify::event::RemoveKind::File),
            &["C:\\data\\opencode\\opencode.db"],
        );
        assert!(!is_opencode_change(&removed, db));
    }

    #[test]
    fn is_opencode_change_matches_the_name_ignoring_case_but_not_the_folder() {
        let db = Path::new("C:\\data\\opencode\\opencode.db");
        let other_case = notify_event(
            notify::EventKind::Modify(notify::event::ModifyKind::Any),
            &["C:\\data\\opencode\\OpenCode.DB"],
        );
        assert!(is_opencode_change(&other_case, db));
        let other_wal_case = notify_event(
            notify::EventKind::Modify(notify::event::ModifyKind::Any),
            &["C:\\data\\opencode\\OpenCode.DB-WAL"],
        );
        assert!(is_opencode_change(&other_wal_case, db));
        let same_name_other_folder = notify_event(
            notify::EventKind::Modify(notify::event::ModifyKind::Any),
            &["C:\\other\\opencode.db"],
        );
        assert!(!is_opencode_change(&same_name_other_folder, db));
    }
}
