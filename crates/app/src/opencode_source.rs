use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{DateTime, Utc};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags, params};

use magic_island_core::opencode::{
    OpenCodeAnswer, OpenCodeSessionRow, SessionTotals, parse_answer, parse_session_model,
};

const SESSIONS_SINCE: &str = "select id, parent_id, directory, title, time_busy, time_idle, time_updated, cost, model from session_v2 where time_updated >= ?1";
const WEEK_ANSWERS: &str = "select id, session_id, time_created, time_updated, data from session_message where type = 'assistant' and time_created >= ?1";
const ANSWERS_AFTER: &str = "select id, session_id, time_created, time_updated, data from session_message where time_created >= ?1 and type = 'assistant' and time_updated >= ?2";
const BUSY_TIMEOUT: Duration = Duration::from_secs(1);
const ABANDONED_AFTER_MS: i64 = 60 * 60 * 1000;
const WAL_HEADER_BYTES: usize = 48;

#[derive(Debug, PartialEq, Eq)]
pub struct ChangeStamp {
    header: [u8; WAL_HEADER_BYTES],
    wal_len: u64,
}

pub fn change_stamp(db: &Path) -> Option<ChangeStamp> {
    let folder = db.parent()?;
    let name = db.file_name()?.to_string_lossy();
    let mut header = [0_u8; WAL_HEADER_BYTES];
    let mut shm = File::open(folder.join(format!("{name}-shm"))).ok()?;
    shm.read_exact(&mut header).ok()?;
    let wal_len = fs::metadata(folder.join(format!("{name}-wal"))).ok()?.len();
    Some(ChangeStamp { header, wal_len })
}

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
    path: PathBuf,
    week_read: bool,
    week_start: i64,
    session_updated: Option<i64>,
    answer_updated: Option<i64>,
    newest_created: Option<i64>,
    streaming: BTreeMap<(String, String), i64>,
}

pub(crate) fn open_read_only(path: &Path) -> rusqlite::Result<Connection> {
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    connection.busy_timeout(BUSY_TIMEOUT)?;
    Ok(connection)
}

impl OpenCodeReader {
    pub fn new(path: PathBuf, week_start: DateTime<Utc>) -> OpenCodeReader {
        OpenCodeReader {
            path,
            week_read: false,
            week_start: week_start.timestamp_millis(),
            session_updated: None,
            answer_updated: None,
            newest_created: None,
            streaming: BTreeMap::new(),
        }
    }

    pub fn read_week(&mut self, week_start: DateTime<Utc>) -> rusqlite::Result<OpenCodeRows> {
        self.read_week_from(week_start.timestamp_millis())
    }

    pub fn read_new(&mut self) -> rusqlite::Result<OpenCodeRows> {
        if !self.week_read {
            return self.read_week_from(self.week_start);
        }
        let floor = self.floor();
        let session_from = self.session_updated.unwrap_or(self.week_start);
        let answer_from = self.answer_updated.unwrap_or(self.week_start);
        let connection = open_read_only(&self.path)?;
        let sessions = fetch_sessions(&connection, session_from)?;
        let answers = fetch_new_answers(&connection, floor, answer_from)?;
        drop(connection);
        self.remember(&sessions, &answers);
        Ok(OpenCodeRows {
            sessions: sessions.into_iter().map(|(row, _)| row).collect(),
            answers: answers.into_iter().filter_map(|item| item.answer).collect(),
        })
    }

    fn read_week_from(&mut self, from: i64) -> rusqlite::Result<OpenCodeRows> {
        let connection = open_read_only(&self.path)?;
        let sessions = fetch_sessions(&connection, from)?;
        let answers = fetch_week_answers(&connection, from)?;
        drop(connection);
        self.remember(&sessions, &answers);
        self.week_read = true;
        self.week_start = from;
        Ok(OpenCodeRows {
            sessions: sessions.into_iter().map(|(row, _)| row).collect(),
            answers: answers.into_iter().filter_map(|item| item.answer).collect(),
        })
    }

    fn remember(
        &mut self,
        sessions: &[(OpenCodeSessionRow, Option<i64>)],
        answers: &[FetchedAnswer],
    ) {
        for (_, updated) in sessions {
            if let Some(updated) = updated {
                self.session_updated = Some(self.session_updated.unwrap_or(*updated).max(*updated));
            }
        }
        for item in answers {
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
                self.streaming.insert(item.identity.clone(), item.created);
            }
        }
        forget_abandoned(&mut self.streaming, self.newest_created);
    }

    fn floor(&self) -> i64 {
        let streaming = self.streaming.values().copied().min();
        streaming.or(self.newest_created).unwrap_or(self.week_start)
    }
}

fn fetch_sessions(
    connection: &Connection,
    from: i64,
) -> rusqlite::Result<Vec<(OpenCodeSessionRow, Option<i64>)>> {
    let mut statement = connection.prepare(SESSIONS_SINCE)?;
    let mut rows = Vec::new();
    for fetched in statement.query_map(params![from], session_from_row)? {
        let (row, updated) = fetched?;
        if let Some(row) = row {
            rows.push((row, updated));
        }
    }
    Ok(rows)
}

fn fetch_week_answers(connection: &Connection, from: i64) -> rusqlite::Result<Vec<FetchedAnswer>> {
    let mut statement = connection.prepare(WEEK_ANSWERS)?;
    collect_answers(statement.query_map(params![from], answer_from_row)?)
}

fn fetch_new_answers(
    connection: &Connection,
    from: i64,
    updated_from: i64,
) -> rusqlite::Result<Vec<FetchedAnswer>> {
    let mut statement = connection.prepare(ANSWERS_AFTER)?;
    collect_answers(statement.query_map(params![from, updated_from], answer_from_row)?)
}

fn collect_answers(
    fetched: impl Iterator<Item = rusqlite::Result<Option<FetchedAnswer>>>,
) -> rusqlite::Result<Vec<FetchedAnswer>> {
    let mut answers = Vec::new();
    for item in fetched {
        if let Some(item) = item? {
            answers.push(item);
        }
    }
    Ok(answers)
}

fn session_from_row(
    row: &rusqlite::Row<'_>,
) -> rusqlite::Result<(Option<OpenCodeSessionRow>, Option<i64>)> {
    let updated = row.get::<_, Option<i64>>(6)?;
    let Some(id) = row.get::<_, Option<String>>(0)? else {
        return Ok((None, updated));
    };
    let totals = session_totals(row)?;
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
            totals,
        }),
        updated,
    ))
}

fn session_totals(row: &rusqlite::Row<'_>) -> rusqlite::Result<Option<SessionTotals>> {
    let cost = match row.get_ref(7)? {
        ValueRef::Integer(value) => value as f64,
        ValueRef::Real(value) => value,
        _ => return Ok(None),
    };
    let model = match row.get_ref(8)? {
        ValueRef::Text(text) => std::str::from_utf8(text).ok().and_then(parse_session_model),
        _ => None,
    };
    Ok(Some(SessionTotals {
        model,
        reported_cost: if cost.is_finite() && cost > 0.0 {
            cost
        } else {
            0.0
        },
    }))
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
                     time_updated integer,
                     cost real,
                     tokens_input integer,
                     tokens_output integer,
                     tokens_reasoning integer,
                     tokens_cache_read integer,
                     tokens_cache_write integer,
                     model text
                 );
                 create table session_message (
                     id text primary key,
                     session_id text,
                     type text,
                     time_created integer,
                     time_updated integer,
                     data text
                 );
                 create index session_message_time_created_idx on session_message (time_created);
                 create index session_message_session_time_created_id_idx on session_message (session_id, time_created, id);",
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

    pub(crate) struct FixtureTotals<'a> {
        pub(crate) cost: f64,
        pub(crate) input: i64,
        pub(crate) output: i64,
        pub(crate) reasoning: i64,
        pub(crate) cache_read: i64,
        pub(crate) cache_write: i64,
        pub(crate) model: Option<&'a str>,
    }

    pub(crate) fn insert_session_with_totals(
        db: &Connection,
        id: &str,
        busy: i64,
        idle: Option<i64>,
        updated: i64,
        totals: &FixtureTotals<'_>,
    ) {
        db.execute(
            "insert into session_v2 (id, parent_id, directory, title, time_busy, time_idle, \
             time_updated, cost, tokens_input, tokens_output, tokens_reasoning, \
             tokens_cache_read, tokens_cache_write, model)
             values (?1, null, 'J:\\proj\\demo', 'Fix the build', ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                id,
                busy,
                idle,
                updated,
                totals.cost,
                totals.input,
                totals.output,
                totals.reasoning,
                totals.cache_read,
                totals.cache_write,
                totals.model
            ],
        )
        .expect("the session row with totals inserts");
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
    use super::fixtures::{
        answer_data, create_fixture_db, insert_answer, insert_session, insert_session_with_totals,
    };
    use super::{
        ANSWERS_AFTER, OpenCodeReader, OpenCodeRows, WEEK_ANSWERS, change_stamp,
        is_opencode_change, open_read_only,
    };
    use chrono::{DateTime, Utc};
    use magic_island_core::opencode::{OpenCodeAnswer, OpenCodeSessionRow, SessionTotals};
    use magic_island_core::pricing::TokenUsage;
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
                "magic-island-oc-source-{name}-{}",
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

    fn base() -> i64 {
        ms("2026-11-25T10:00:00Z")
    }

    fn at(millis: i64) -> DateTime<Utc> {
        DateTime::from_timestamp_millis(millis).expect("a timestamp inside the chrono range")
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
            totals: None,
        }
    }

    fn session_with_totals(id: &str, totals: SessionTotals) -> OpenCodeSessionRow {
        OpenCodeSessionRow {
            totals: Some(totals),
            ..session_row(id, "J:\\proj\\demo", "Fix the build", None, None)
        }
    }

    fn totals(model: Option<&str>, cost: f64) -> SessionTotals {
        SessionTotals {
            model: model.map(str::to_string),
            reported_cost: cost,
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

    fn message_ids(answers: &[OpenCodeAnswer]) -> Vec<&str> {
        answers
            .iter()
            .map(|answer| answer.message_id.as_str())
            .collect()
    }

    fn query_plan(db: &Path, sql: &str, params: &[&dyn rusqlite::ToSql]) -> String {
        let connection = Connection::open(db).expect("the fixture opens for a plan");
        let mut statement = connection
            .prepare(&format!("explain query plan {sql}"))
            .expect("the query plan explains");
        let detail: Vec<String> = statement
            .query_map(params, |row| row.get::<_, String>(3))
            .expect("the plan reads")
            .map(Result::unwrap)
            .collect();
        detail.join(" | ")
    }

    #[test]
    fn read_week_reads_sessions_with_their_totals_and_only_this_week_answers() {
        let dir = TempDir::new("read-week");
        let db = dir.db("opencode");
        let connection = create_fixture_db(&db, true);
        insert_session_with_totals(
            &connection,
            "s1",
            ms("2026-11-25T10:00:00Z"),
            None,
            ms("2026-11-25T10:05:00Z"),
            &crate::opencode_source::fixtures::FixtureTotals {
                cost: 8.0,
                input: 1_000_000,
                output: 20,
                reasoning: 5,
                cache_read: 7,
                cache_write: 3,
                model: Some(
                    r#"{"id":"qwen3.8-flash-next","providerID":"gateway","variant":"max"}"#,
                ),
            },
        );
        insert_session(
            &connection,
            "s0",
            ms("2026-11-20T10:00:00Z"),
            None,
            ms("2026-11-20T10:05:00Z"),
        );
        insert_session(
            &connection,
            "s2",
            ms("2026-11-25T11:00:00Z"),
            None,
            ms("2026-11-25T11:05:00Z"),
        );
        insert_session_with_totals(
            &connection,
            "s3",
            ms("2026-11-25T12:00:00Z"),
            None,
            ms("2026-11-25T12:05:00Z"),
            &crate::opencode_source::fixtures::FixtureTotals {
                cost: -2.0,
                input: 10,
                output: 0,
                reasoning: 0,
                cache_read: 0,
                cache_write: 0,
                model: None,
            },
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

        let mut reader = OpenCodeReader::new(db.clone(), week_start());
        let rows = reader.read_week(week_start()).expect("the week reads");

        assert_eq!(
            rows.sessions,
            vec![
                OpenCodeSessionRow {
                    busy: Some(utc("2026-11-25T10:00:00Z")),
                    ..session_with_totals(
                        "s1",
                        SessionTotals {
                            model: Some("gateway/qwen3.8-flash-next".to_string()),
                            reported_cost: 8.0,
                        }
                    )
                },
                session_row(
                    "s2",
                    "J:\\proj\\demo",
                    "Fix the build",
                    Some("2026-11-25T11:00:00Z"),
                    None,
                ),
                OpenCodeSessionRow {
                    busy: Some(utc("2026-11-25T12:00:00Z")),
                    ..session_with_totals("s3", totals(None, 0.0))
                },
            ],
            "rows carry OpenCode's own totals; a negative cost clamps to zero and NULL totals read as none"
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
            )],
            "only answers created this week are read individually; a pre-week answer must never be read"
        );
    }

    #[test]
    fn read_new_reads_the_week_when_the_week_was_never_read() {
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

        let mut reader = OpenCodeReader::new(db.clone(), week_start());
        let rows = reader
            .read_new()
            .expect("the first read_new reads the week itself");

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
                1,
            )]
        );
    }

    #[test]
    fn read_new_returns_the_new_answer_and_repeats_the_rows_at_the_mark() {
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

        let mut reader = OpenCodeReader::new(db.clone(), week_start());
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
            vec![
                answer(
                    "s1",
                    "m1",
                    "2026-11-25T10:00:00Z",
                    Some("2026-11-25T10:01:00Z"),
                    "claude/claude-opus-5-5",
                    1,
                ),
                answer(
                    "s1",
                    "m2",
                    "2026-11-25T10:10:00Z",
                    Some("2026-11-25T10:11:00Z"),
                    "claude/claude-opus-5-5",
                    1,
                ),
            ],
            "the row at the mark is read once more, which is harmless: sessions and answers are keyed by id"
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

        let mut reader = OpenCodeReader::new(db.clone(), week_start());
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

        let mut reader = OpenCodeReader::new(db.clone(), week_start());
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
                totals: None,
            }]
        );
    }

    #[test]
    fn read_new_repeats_the_rows_at_the_mark_of_an_unchanged_database() {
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

        let mut reader = OpenCodeReader::new(db.clone(), week_start());
        reader.read_week(week_start()).expect("the week reads");

        let first = reader.read_new().expect("nothing changed");
        let second = reader.read_new().expect("nothing changed");
        assert_eq!(first, second);
        assert_eq!(
            first,
            OpenCodeRows {
                sessions: vec![session_row(
                    "s1",
                    "J:\\proj\\demo",
                    "Fix the build",
                    Some("2026-11-25T10:00:00Z"),
                    None,
                )],
                answers: vec![answer(
                    "s1",
                    "m1",
                    "2026-11-25T10:00:00Z",
                    Some("2026-11-25T10:01:00Z"),
                    "claude/claude-opus-5-5",
                    1,
                )],
            }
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

        let mut reader = OpenCodeReader::new(db.clone(), week_start());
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
        assert_eq!(message_ids(&middle.answers), ["m-new", "m-later"]);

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

        assert_eq!(message_ids(&rows.answers), ["m-old", "m-later"]);
        let old = rows
            .answers
            .iter()
            .find(|answer| answer.message_id == "m-old")
            .expect("the slow answer is read");
        assert_eq!(old.completed, Some(utc("2026-11-25T10:40:00Z")));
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
        let mut reader = OpenCodeReader::new(db.clone(), week_start());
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
        let mut reader = OpenCodeReader::new(db.clone(), week_start());
        reader.read_week(week_start()).expect("the week reads");
        assert!(reader.streaming.is_empty());
        assert_eq!(reader.floor(), ms("2026-11-25T10:00:00Z"));
    }

    #[test]
    fn an_odd_session_row_never_blanks_the_other_sessions() {
        let dir = TempDir::new("odd-rows");
        let db = dir.db("opencode");
        let writer = create_fixture_db(&db, true);
        for (id, cost, model) in [
            ("good", "4.5", r#"'{"id":"m","providerID":"p"}'"#),
            ("text-cost", "'x'", "null"),
            ("number-model", "1.25", "42"),
            ("integer-cost", "4", "null"),
            ("infinite-cost", "9e999", "null"),
        ] {
            writer
                .execute(
                    &format!(
                        "insert into session_v2 (id, parent_id, directory, title, time_busy, \
                         time_idle, time_updated, cost, model) \
                         values ('{id}', null, 'd', 't', null, null, ?1, {cost}, {model})"
                    ),
                    params![base()],
                )
                .expect("the odd row inserts");
        }
        drop(writer);

        let mut reader = OpenCodeReader::new(db.clone(), week_start());
        let rows = reader
            .read_week(week_start())
            .expect("odd rows never fail the read");
        let read: Vec<(String, Option<SessionTotals>)> = rows
            .sessions
            .into_iter()
            .map(|row| (row.id, row.totals))
            .collect();
        assert_eq!(
            read,
            vec![
                ("good".to_string(), Some(totals(Some("p/m"), 4.5))),
                ("text-cost".to_string(), None),
                ("number-model".to_string(), Some(totals(None, 1.25))),
                ("integer-cost".to_string(), Some(totals(None, 4.0))),
                ("infinite-cost".to_string(), Some(totals(None, 0.0))),
            ]
        );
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

        let mut reader = OpenCodeReader::new(db.clone(), week_start());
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
        let mut reader = OpenCodeReader::new(db.clone(), week_start());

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
    fn read_new_reads_a_database_created_after_the_reader_was_made() {
        let dir = TempDir::new("late-database");
        let db = dir.db("opencode");
        let mut reader = OpenCodeReader::new(db.clone(), week_start());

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

        let rows = reader
            .read_new()
            .expect("a database created after the reader was made still reads");
        assert_eq!(rows.sessions.len(), 1);
        assert_eq!(rows.answers.len(), 1);
    }

    #[test]
    fn read_new_reads_the_week_after_a_week_read_that_failed_on_a_locked_database() {
        let dir = TempDir::new("locked-week");
        let db = dir.db("opencode");
        let writer = create_fixture_db(&db, true);
        writer
            .execute_batch("pragma journal_mode = delete; begin exclusive;")
            .expect("the write lock holds");
        insert_session(
            &writer,
            "s1",
            ms("2026-11-25T10:00:00Z"),
            None,
            ms("2026-11-25T10:05:00Z"),
        );
        insert_answer(
            &writer,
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

        let mut reader = OpenCodeReader::new(db.clone(), week_start());
        assert!(
            reader.read_week(week_start()).is_err(),
            "a week read during a held write lock must fail"
        );
        writer.execute_batch("commit;").expect("the writer commits");

        let rows = reader
            .read_new()
            .expect("the week still reads after the failed read");
        assert_eq!(rows.sessions.len(), 1);
        assert_eq!(rows.answers.len(), 1);
    }

    #[test]
    fn a_session_updated_in_the_same_millisecond_as_the_mark_is_read() {
        let dir = TempDir::new("same-ms-session");
        let db = dir.db("opencode");
        let writer = create_fixture_db(&db, true);
        insert_session(&writer, "a", base(), None, base() + 100);
        let mut reader = OpenCodeReader::new(db.clone(), week_start());
        reader.read_week(week_start()).expect("the week reads");

        insert_session(&writer, "b", base(), None, base() + 200);
        reader.read_new().expect("the new session reads");
        writer
            .execute(
                "update session_v2 set time_idle = ?2, time_updated = ?2 where id = ?1",
                params!["a", base() + 200],
            )
            .expect("session a closes");

        let rows = reader.read_new().expect("the closed session reads");
        let closed = rows
            .sessions
            .iter()
            .find(|row| row.id == "a")
            .expect("a session updated in the same millisecond as the mark is read");
        assert_eq!(closed.idle, Some(at(base() + 200)));
    }

    #[test]
    fn a_completion_written_in_the_same_millisecond_as_the_newest_update_is_read() {
        let dir = TempDir::new("same-ms");
        let db = dir.db("opencode");
        let writer = create_fixture_db(&db, true);
        insert_session(&writer, "s1", base(), None, base());
        let mut reader = OpenCodeReader::new(db.clone(), week_start());
        reader.read_week(week_start()).expect("the week reads");

        insert_answer(
            &writer,
            "slow",
            "s1",
            "assistant",
            base() + 10,
            base() + 10,
            &answer_data(base() + 10, None, "claude-opus-5-5", 0, 1),
        );
        insert_answer(
            &writer,
            "fast",
            "s1",
            "assistant",
            base() + 20,
            base() + 30,
            &answer_data(base() + 20, Some(base() + 30), "claude-opus-5-5", 0, 1),
        );
        reader.read_new().expect("both answers read");
        writer
            .execute(
                "update session_message set time_updated = ?2, data = ?3 where id = ?1",
                params![
                    "slow",
                    base() + 30,
                    answer_data(base() + 10, Some(base() + 30), "claude-opus-5-5", 0, 1_000)
                ],
            )
            .expect("the slow answer completes in the newest millisecond");

        let rows = reader.read_new().expect("the completion reads");
        let slow = rows
            .answers
            .iter()
            .find(|answer| answer.message_id == "slow")
            .expect("a completion written in the same millisecond as the newest update is read");
        assert_eq!(slow.usage.output, 1_000);
        assert_eq!(slow.completed, Some(at(base() + 30)));
    }

    #[test]
    fn an_answer_inserted_after_a_newer_one_is_read_when_stamped_at_the_mark() {
        let dir = TempDir::new("out-of-order");
        let db = dir.db("opencode");
        let writer = create_fixture_db(&db, true);
        insert_session(&writer, "s1", base(), None, base());
        let mut reader = OpenCodeReader::new(db.clone(), week_start());
        reader.read_week(week_start()).expect("the week reads");

        insert_answer(
            &writer,
            "newer",
            "s1",
            "assistant",
            base() + 20,
            base() + 20,
            &answer_data(base() + 20, Some(base() + 20), "claude-opus-5-5", 0, 1),
        );
        reader.read_new().expect("the newer answer reads");
        insert_answer(
            &writer,
            "later",
            "s1",
            "assistant",
            base() + 20,
            base() + 20,
            &answer_data(base() + 20, Some(base() + 20), "claude-opus-5-5", 0, 1_000),
        );

        let rows = reader.read_new().expect("the later answer reads");
        let later = rows
            .answers
            .iter()
            .find(|answer| answer.message_id == "later")
            .expect("an answer inserted after a newer one but stamped at the mark is read");
        assert_eq!(later.usage.output, 1_000);
    }

    #[test]
    fn the_database_can_be_deleted_after_a_read() {
        let dir = TempDir::new("delete");
        let db = dir.db("opencode");
        let writer = create_fixture_db(&db, true);
        insert_session(&writer, "s1", base(), None, base());
        drop(writer);

        let mut reader = OpenCodeReader::new(db.clone(), week_start());
        reader.read_week(week_start()).expect("the week reads");
        reader.read_new().expect("the new rows read");

        fs::remove_file(&db).expect(
            "OpenCode cannot delete or replace opencode.db while the island runs: the reader holds the file",
        );
    }

    #[test]
    fn a_week_without_activity_reads_no_answers() {
        let dir = TempDir::new("history");
        let db = dir.db("opencode");
        let writer = create_fixture_db(&db, true);
        writer.execute_batch("begin").expect("the batch starts");
        for session in 0..20 {
            let at = ms("2026-06-01T00:00:00Z") + session * 3_600_000;
            insert_session(
                &writer,
                &format!("old{session}"),
                at,
                Some(at + 60_000),
                at + 60_000,
            );
        }
        writer.execute_batch("commit;").expect("the batch commits");
        drop(writer);

        let mut reader = OpenCodeReader::new(db.clone(), week_start());
        let week = reader.read_week(week_start()).expect("the week reads");
        assert_eq!(week, OpenCodeRows::default());

        let new = reader.read_new().expect("nothing happened this week");
        assert_eq!(
            new,
            OpenCodeRows::default(),
            "a week without OpenCode activity must not load the session history"
        );
    }

    #[test]
    fn the_read_only_connection_refuses_a_write() {
        let dir = TempDir::new("read-only");
        let db = dir.db("opencode");
        let writer = create_fixture_db(&db, true);
        insert_session(&writer, "s1", base(), None, base());
        drop(writer);

        let connection = open_read_only(&db).expect("the connection opens the way the reader does");
        let outcome = connection.execute("insert into session_v2 (id) values ('evil')", []);
        assert!(
            outcome.is_err(),
            "a write through the reader path succeeded"
        );
    }

    #[test]
    fn the_change_stamp_repeats_without_a_write_and_differs_after_one() {
        let dir = TempDir::new("stamp");
        let db = dir.db("opencode");
        let _keeper = create_fixture_db(&db, false);
        let first = change_stamp(&db).expect("a running wal-mode database keeps a shm header");
        let second = change_stamp(&db).expect("the shm header is still there");
        assert_eq!(
            first, second,
            "two reads with no write in between see the same stamp"
        );

        let writer = Connection::open(&db).expect("a second connection opens");
        insert_session(&writer, "s1", base(), None, base() + 100);
        let third = change_stamp(&db).expect("the shm header is still there after the commit");
        assert_ne!(
            first, third,
            "a commit through another connection changes the stamp"
        );
    }

    #[test]
    fn the_change_stamp_differs_after_a_write_that_reuses_a_restarted_wal() {
        let dir = TempDir::new("stamp-restart");
        let db = dir.db("opencode");
        let writer = create_fixture_db(&db, false);
        for n in 0..20 {
            insert_session(&writer, &format!("s{n}"), base(), None, base() + n);
        }
        let checkpointer = Connection::open(&db).expect("a second connection opens");
        checkpointer
            .query_row("pragma wal_checkpoint(RESTART)", [], |_| Ok(()))
            .expect("the checkpoint restarts the wal");
        let wal = dir.path.join("opencode.db-wal");
        let wal_before = fs::metadata(&wal).expect("the wal stays").len();
        let before = change_stamp(&db).expect("the shm header is there");

        insert_session(&writer, "late", base(), None, base() + 100);

        assert_eq!(
            fs::metadata(&wal).expect("the wal stays").len(),
            wal_before,
            "the write reuses the start of the restarted wal without growing it"
        );
        assert_ne!(
            before,
            change_stamp(&db).expect("the shm header is still there"),
            "a commit that leaves the wal length alone still changes the stamp"
        );
    }

    #[test]
    fn the_change_stamp_is_none_when_the_database_has_no_shm_file() {
        let dir = TempDir::new("stamp-none");
        let db = dir.db("opencode");
        let writer = create_fixture_db(&db, false);
        drop(writer);
        assert_eq!(
            change_stamp(&db),
            None,
            "a database whose last connection closed checkpoints and removes the shm file"
        );
    }

    #[test]
    fn a_thousand_change_stamps_are_measured() {
        let dir = TempDir::new("stamp-cost");
        let db = dir.db("opencode");
        let keeper = create_fixture_db(&db, false);
        insert_session(&keeper, "s1", base(), None, base());

        let mut runs: Vec<Duration> = Vec::new();
        for _ in 0..1_000 {
            let started = Instant::now();
            let stamp = change_stamp(&db);
            runs.push(started.elapsed());
            assert!(
                stamp.is_some(),
                "the running fixture database has a shm file"
            );
        }
        runs.sort();
        eprintln!(
            "change_stamp cost: 1 000 reads of the shm header, median {:?}, max {:?}",
            runs[500], runs[999]
        );
        assert!(
            runs[500] < Duration::from_millis(1),
            "a change stamp must cost microseconds, not a database read: median {:?}",
            runs[500]
        );
    }

    #[test]
    fn the_week_answer_query_uses_the_time_created_index() {
        let dir = TempDir::new("plan-week");
        let db = dir.db("opencode");
        let writer = create_fixture_db(&db, false);
        drop(writer);

        let plan = query_plan(&db, WEEK_ANSWERS, &[&0_i64]);
        eprintln!("k5c week answers plan: {plan}");
        assert!(
            plan.contains("USING INDEX session_message_time_created_idx"),
            "the week answers query does not use the time_created index: {plan}"
        );
    }

    #[test]
    fn a_forty_thousand_answer_session_stores_only_this_week_answers_and_reads_cold_in_two_seconds()
    {
        let dir = TempDir::new("plan-40k");
        let db = dir.db("opencode");
        let connection = create_fixture_db(&db, false);
        connection.execute_batch("begin").expect("the batch starts");
        insert_session_with_totals(
            &connection,
            "long",
            ms("2026-08-01T00:00:00Z"),
            None,
            ms("2026-11-25T10:05:00Z"),
            &crate::opencode_source::fixtures::FixtureTotals {
                cost: 80.0,
                input: 48_000_000,
                output: 12_000_000,
                reasoning: 0,
                cache_read: 360_000_000,
                cache_write: 0,
                model: Some(r#"{"id":"qwen3.8-flash-next","providerID":"gateway"}"#),
            },
        );
        let start = ms("2026-08-01T00:00:00Z");
        let end = ms("2026-11-22T23:59:00Z");
        let step = (end - start) / 40_000;
        let text = "q".repeat(2_048);
        for a in 0..40_000 {
            let at = start + a * step;
            let data = format!(
                r#"{{"time":{{"created":{at},"completed":{at}}},"model":{{"id":"qwen3.8-flash-next","providerID":"gateway"}},"cost":0.002,"tokens":{{"input":1200,"output":300,"cache":{{"read":9000,"write":0}}}},"content":[{{"type":"text","text":"{text}"}}]}}"#
            );
            insert_answer(
                &connection,
                &format!("msg_{a:026}"),
                "long",
                "assistant",
                at,
                at,
                &data,
            );
        }
        let week_at = ms("2026-11-25T09:00:00Z");
        insert_answer(
            &connection,
            "msg_week",
            "long",
            "assistant",
            week_at,
            week_at,
            &answer_data(week_at, Some(week_at), "qwen3.8-flash-next", 1_000, 0),
        );
        connection.execute_batch("commit;").expect("commits");
        drop(connection);

        let mut reader = OpenCodeReader::new(db.clone(), week_start());
        let started = Instant::now();
        let rows = reader
            .read_week(week_start())
            .expect("the cold week read succeeds");
        let elapsed = started.elapsed();
        eprintln!("k5e 40 000-answer fixture cold read: {elapsed:?}");
        assert!(
            elapsed < Duration::from_secs(2),
            "a cold read of the 40 000-answer fixture must not crawl: {elapsed:?}"
        );
        assert_eq!(
            message_ids(&rows.answers),
            vec!["msg_week"],
            "the 40 000 pre-week answers must not be read or stored individually"
        );
        assert_eq!(rows.sessions.len(), 1);
        let stored = rows.sessions[0]
            .totals
            .as_ref()
            .expect("the session row carries OpenCode's own totals");
        assert_eq!(stored.reported_cost, 80.0, "{stored:?}");
        assert_eq!(
            stored.model.as_deref(),
            Some("gateway/qwen3.8-flash-next"),
            "{stored:?}"
        );
    }

    #[test]
    fn the_incremental_answer_query_uses_the_time_created_index() {
        let dir = TempDir::new("plan-new");
        let db = dir.db("opencode");
        let writer = create_fixture_db(&db, false);
        drop(writer);

        let plan = query_plan(&db, ANSWERS_AFTER, &[&0_i64, &0_i64]);
        eprintln!("k5a incremental answers plan: {plan}");
        assert!(
            plan.contains("USING INDEX session_message_time_created_idx"),
            "the incremental answers query does not use the time_created index: {plan}"
        );
    }

    #[test]
    fn a_connection_open_costs_less_than_a_millisecond() {
        let dir = TempDir::new("open-cost");
        let db = dir.db("opencode");
        let writer = create_fixture_db(&db, true);
        insert_session(&writer, "s1", base(), None, base());
        insert_answer(
            &writer,
            "m1",
            "s1",
            "assistant",
            base(),
            base(),
            &answer_data(base(), Some(base()), "claude-opus-5-5", 1, 0),
        );
        drop(writer);

        for _ in 0..3 {
            let connection = open_read_only(&db).expect("the fixture opens");
            let rows: i64 = connection
                .query_row("select count(*) from session_message", [], |row| row.get(0))
                .expect("the warm-up query reads");
            assert_eq!(rows, 1);
        }
        let started = Instant::now();
        for _ in 0..100 {
            let connection = open_read_only(&db).expect("the fixture opens");
            drop(connection);
        }
        let per_open = started.elapsed() / 100;
        eprintln!("k5a: a read-only connection open costs {per_open:?}");

        let started = Instant::now();
        for _ in 0..100 {
            let connection = open_read_only(&db).expect("the fixture opens");
            let rows: i64 = connection
                .query_row("select count(*) from session_message", [], |row| row.get(0))
                .expect("the query reads");
            assert_eq!(rows, 1);
            drop(connection);
        }
        let per_read = started.elapsed() / 100;
        eprintln!("k5a: open plus one query costs {per_read:?}");
        assert!(per_open < Duration::from_millis(1), "{per_open:?}");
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
