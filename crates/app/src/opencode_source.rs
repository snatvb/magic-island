use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{DateTime, Utc};
use rusqlite::{Connection, OpenFlags, params};

use agent_island_core::opencode::{
    OpenCodeAnswer, OpenCodeHistory, OpenCodeSessionRow, parse_answer,
};
use agent_island_core::pricing::{PriceTable, Speed, TokenUsage};

const SESSIONS_SINCE: &str = "select id, parent_id, directory, title, time_busy, time_idle, time_updated from session_v2 where time_updated >= ?1";
const WEEK_ANSWERS: &str = "select id, session_id, time_created, time_updated, data from session_message where type = 'assistant' and time_created >= ?1";
const PRE_WEEK_ANSWERS: &str = "select id, session_id, time_created, time_updated, data from session_message where type = 'assistant' and json_valid(data) = 1 and session_id in (select id from session_v2 where time_updated >= ?1) and time_created < ?2 order by session_id, id";
const PRE_WEEK_FOR_SESSION: &str = "select id, session_id, time_created, time_updated, data from session_message where type = 'assistant' and json_valid(data) = 1 and session_id = ?1 and time_created < ?2 order by id";
const ANSWERS_AFTER: &str = "select id, session_id, time_created, time_updated, data from session_message where time_created >= ?1 and type = 'assistant' and time_updated >= ?2";
const BUSY_TIMEOUT: Duration = Duration::from_secs(1);
const ABANDONED_AFTER_MS: i64 = 60 * 60 * 1000;

#[derive(Debug, Default, PartialEq)]
pub struct OpenCodeRows {
    pub sessions: Vec<OpenCodeSessionRow>,
    pub answers: Vec<OpenCodeAnswer>,
    pub history: Vec<OpenCodeHistory>,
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
    streamed_done: BTreeSet<(String, String)>,
}

fn open_read_only(path: &Path) -> rusqlite::Result<Connection> {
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
            streamed_done: BTreeSet::new(),
        }
    }

    pub fn read_week(
        &mut self,
        week_start: DateTime<Utc>,
        prices: &PriceTable,
    ) -> rusqlite::Result<OpenCodeRows> {
        self.read_week_from(week_start.timestamp_millis(), prices)
    }

    pub fn read_new(
        &mut self,
        prices: &PriceTable,
        loaded_history: &BTreeSet<String>,
    ) -> rusqlite::Result<OpenCodeRows> {
        if !self.week_read {
            return self.read_week_from(self.week_start, prices);
        }
        let floor = self.floor();
        let session_from = self.session_updated.unwrap_or(self.week_start);
        let answer_from = self.answer_updated.unwrap_or(self.week_start);
        let mut history = Vec::new();
        let connection = open_read_only(&self.path)?;
        let sessions = fetch_sessions(&connection, session_from)?;
        let answers = fetch_new_answers(
            &connection,
            floor,
            answer_from,
            self.week_start,
            &self.streaming,
            loaded_history,
        )?;
        for item in &answers {
            if item.completed
                && item.created < self.week_start
                && self.streaming.contains_key(&item.identity)
            {
                self.streamed_done.insert(item.identity.clone());
            }
        }
        for (row, _) in &sessions {
            if !loaded_history.contains(&row.id) {
                let pre_week = fetch_pre_week(
                    &connection,
                    PRE_WEEK_FOR_SESSION,
                    &[&row.id, &self.week_start],
                    prices,
                    |session, id| {
                        let identity = (session.to_string(), id.to_string());
                        self.streaming.contains_key(&identity)
                            || self.streamed_done.contains(&identity)
                    },
                )?;
                history.extend(pre_week.history);
            }
        }
        drop(connection);
        self.remember(&sessions, &answers);
        Ok(OpenCodeRows {
            sessions: sessions.into_iter().map(|(row, _)| row).collect(),
            answers: answers.into_iter().filter_map(|item| item.answer).collect(),
            history,
        })
    }

    fn read_week_from(&mut self, from: i64, prices: &PriceTable) -> rusqlite::Result<OpenCodeRows> {
        let connection = open_read_only(&self.path)?;
        let sessions = fetch_sessions(&connection, from)?;
        let mut answers = fetch_week_answers(&connection, from)?;
        let pre_week = fetch_pre_week(
            &connection,
            PRE_WEEK_ANSWERS,
            &[&from, &from],
            prices,
            |_, _| false,
        )?;
        drop(connection);
        answers.extend(pre_week.streamed);
        self.remember(&sessions, &answers);
        self.week_read = true;
        self.week_start = from;
        self.streamed_done.clear();
        Ok(OpenCodeRows {
            sessions: sessions.into_iter().map(|(row, _)| row).collect(),
            answers: answers.into_iter().filter_map(|item| item.answer).collect(),
            history: pre_week.history,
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

struct PreWeek {
    history: Vec<OpenCodeHistory>,
    streamed: Vec<FetchedAnswer>,
}

enum PreWeekRow {
    Completed(OpenCodeAnswer),
    Streaming(FetchedAnswer),
}

struct PreWeekTotal {
    usage: TokenUsage,
    reported_cost: f64,
    cost_usd: f64,
    last_at: DateTime<Utc>,
}

impl PreWeekTotal {
    fn new(answer: &OpenCodeAnswer, prices: &PriceTable) -> PreWeekTotal {
        PreWeekTotal {
            usage: answer.usage,
            reported_cost: answer.reported_cost,
            cost_usd: answer_cost(answer, prices),
            last_at: answer.at,
        }
    }

    fn add(&mut self, answer: &OpenCodeAnswer, prices: &PriceTable) {
        self.usage.input += answer.usage.input;
        self.usage.output += answer.usage.output;
        self.usage.cache_read += answer.usage.cache_read;
        self.usage.cache_write_5m += answer.usage.cache_write_5m;
        self.usage.cache_write_1h += answer.usage.cache_write_1h;
        self.reported_cost += answer.reported_cost;
        self.cost_usd += answer_cost(answer, prices);
        self.last_at = self.last_at.max(answer.at);
    }

    fn into_history(self, session_id: String, model: String) -> OpenCodeHistory {
        OpenCodeHistory {
            session_id,
            model,
            usage: self.usage,
            reported_cost: self.reported_cost,
            cost_usd: self.cost_usd,
            last_at: self.last_at,
        }
    }
}

fn answer_cost(answer: &OpenCodeAnswer, prices: &PriceTable) -> f64 {
    prices
        .cost_with_report(
            &answer.model,
            &answer.usage,
            Speed::Standard,
            Some(answer.reported_cost),
        )
        .unwrap_or_default()
}

fn fetch_pre_week(
    connection: &Connection,
    sql: &str,
    bounds: &[&dyn rusqlite::ToSql],
    prices: &PriceTable,
    excluded: impl Fn(&str, &str) -> bool,
) -> rusqlite::Result<PreWeek> {
    let mut statement = connection.prepare(sql)?;
    let mut totals: BTreeMap<(String, String), PreWeekTotal> = BTreeMap::new();
    let mut streamed = Vec::new();
    for item in statement.query_map(bounds, pre_week_from_row)? {
        let Some(item) = item? else {
            continue;
        };
        match item {
            PreWeekRow::Completed(answer) => {
                if excluded(&answer.session_id, &answer.message_id) {
                    continue;
                }
                let key = (answer.session_id.clone(), answer.model.clone());
                match totals.get_mut(&key) {
                    Some(total) => total.add(&answer, prices),
                    None => {
                        totals.insert(key, PreWeekTotal::new(&answer, prices));
                    }
                }
            }
            PreWeekRow::Streaming(item) => streamed.push(item),
        }
    }
    let history = totals
        .into_iter()
        .map(|((session_id, model), total)| total.into_history(session_id, model))
        .collect();
    Ok(PreWeek { history, streamed })
}

fn fetch_new_answers(
    connection: &Connection,
    from: i64,
    updated_from: i64,
    week_start: i64,
    streaming: &BTreeMap<(String, String), i64>,
    loaded_history: &BTreeSet<String>,
) -> rusqlite::Result<Vec<FetchedAnswer>> {
    let mut statement = connection.prepare(ANSWERS_AFTER)?;
    let rows = collect_answers(statement.query_map(params![from, updated_from], answer_from_row)?)?;
    Ok(rows
        .into_iter()
        .filter(|item| !aggregated_before_week(item, week_start, streaming, loaded_history))
        .collect())
}

fn aggregated_before_week(
    item: &FetchedAnswer,
    week_start: i64,
    streaming: &BTreeMap<(String, String), i64>,
    loaded_history: &BTreeSet<String>,
) -> bool {
    item.created < week_start
        && item.completed
        && !streaming.contains_key(&item.identity)
        && loaded_history.contains(&item.identity.0)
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

fn pre_week_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Option<PreWeekRow>> {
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
    let Some(answer) = data
        .as_deref()
        .and_then(|data| parse_answer(&session_id, &id, data))
    else {
        return Ok(None);
    };
    if answer.completed.is_some() {
        return Ok(Some(PreWeekRow::Completed(answer)));
    }
    Ok(Some(PreWeekRow::Streaming(FetchedAnswer {
        identity: (session_id, id),
        created,
        updated,
        completed: false,
        answer: Some(answer),
    })))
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
    use super::{
        ANSWERS_AFTER, OpenCodeReader, OpenCodeRows, PRE_WEEK_ANSWERS, WEEK_ANSWERS,
        fetch_pre_week, fetch_week_answers, is_opencode_change, open_read_only,
    };
    use agent_island_core::opencode::{OpenCodeAnswer, OpenCodeSessionRow};
    use agent_island_core::pricing::{PriceTable, TokenUsage};
    use chrono::{DateTime, Utc};
    use rusqlite::{Connection, params};
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    fn table() -> PriceTable {
        PriceTable::embedded()
    }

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
    fn read_week_reads_week_answers_and_pre_week_totals() {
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
        let rows = reader
            .read_week(week_start(), &table())
            .expect("the week reads");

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
            )],
            "only answers created this week are read individually"
        );
        assert_eq!(rows.history.len(), 1);
        let history = &rows.history[0];
        assert_eq!(history.session_id, "s1");
        assert_eq!(history.model, "claude/claude-opus-5-5");
        assert_eq!(
            history.usage,
            TokenUsage {
                input: 1,
                output: 0,
                cache_read: 0,
                cache_write_5m: 0,
                cache_write_1h: 0,
            }
        );
        assert_eq!(history.reported_cost, 0.0);
        assert!(
            (history.cost_usd - 4.0 / 1_000_000.0).abs() < 1e-12,
            "the total must be the price of the one pre-week answer: {:?}",
            history.cost_usd
        );
        assert_eq!(history.last_at, utc("2026-11-20T10:00:00Z"));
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
            .read_new(&table(), &BTreeSet::new())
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
        reader
            .read_week(week_start(), &table())
            .expect("the week reads");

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
        let rows = reader
            .read_new(&table(), &BTreeSet::new())
            .expect("the new answer reads");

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
        reader
            .read_week(week_start(), &table())
            .expect("the week reads");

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
        let rows = reader
            .read_new(&table(), &BTreeSet::new())
            .expect("the completed answer reads again");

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
        reader
            .read_week(week_start(), &table())
            .expect("the week reads");

        connection
            .execute(
                "update session_v2 set title = 'Renamed', time_updated = ?1 where id = 's1'",
                params![ms("2026-11-25T10:06:00Z")],
            )
            .expect("the session updates");
        let rows = reader
            .read_new(&table(), &BTreeSet::new())
            .expect("the updated session reads again");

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
        reader
            .read_week(week_start(), &table())
            .expect("the week reads");

        let first = reader
            .read_new(&table(), &BTreeSet::new())
            .expect("nothing changed");
        let second = reader
            .read_new(&table(), &BTreeSet::new())
            .expect("nothing changed");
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
                history: vec![],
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
        reader
            .read_week(week_start(), &table())
            .expect("the week reads");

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
        let middle = reader
            .read_new(&table(), &BTreeSet::new())
            .expect("the later answer reads");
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
        let rows = reader
            .read_new(&table(), &BTreeSet::new())
            .expect("the old answer reads again");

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
        reader
            .read_week(week_start(), &table())
            .expect("the week reads");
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
        reader
            .read_week(week_start(), &table())
            .expect("the week reads");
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

        let mut reader = OpenCodeReader::new(db.clone(), week_start());
        let rows = reader
            .read_week(week_start(), &table())
            .expect("the week reads");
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
        let outcome = reader.read_week(week_start(), &table());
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
            .read_new(&table(), &BTreeSet::new())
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
            reader.read_week(week_start(), &table()).is_err(),
            "a week read during a held write lock must fail"
        );
        writer.execute_batch("commit;").expect("the writer commits");

        let rows = reader
            .read_new(&table(), &BTreeSet::new())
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
        reader
            .read_week(week_start(), &table())
            .expect("the week reads");

        insert_session(&writer, "b", base(), None, base() + 200);
        reader
            .read_new(&table(), &BTreeSet::new())
            .expect("the new session reads");
        writer
            .execute(
                "update session_v2 set time_idle = ?2, time_updated = ?2 where id = ?1",
                params!["a", base() + 200],
            )
            .expect("session a closes");

        let rows = reader
            .read_new(&table(), &BTreeSet::new())
            .expect("the closed session reads");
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
        reader
            .read_week(week_start(), &table())
            .expect("the week reads");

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
        reader
            .read_new(&table(), &BTreeSet::new())
            .expect("both answers read");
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

        let rows = reader
            .read_new(&table(), &BTreeSet::new())
            .expect("the completion reads");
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
        reader
            .read_week(week_start(), &table())
            .expect("the week reads");

        insert_answer(
            &writer,
            "newer",
            "s1",
            "assistant",
            base() + 20,
            base() + 20,
            &answer_data(base() + 20, Some(base() + 20), "claude-opus-5-5", 0, 1),
        );
        reader
            .read_new(&table(), &BTreeSet::new())
            .expect("the newer answer reads");
        insert_answer(
            &writer,
            "later",
            "s1",
            "assistant",
            base() + 20,
            base() + 20,
            &answer_data(base() + 20, Some(base() + 20), "claude-opus-5-5", 0, 1_000),
        );

        let rows = reader
            .read_new(&table(), &BTreeSet::new())
            .expect("the later answer reads");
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
        reader
            .read_week(week_start(), &table())
            .expect("the week reads");
        reader
            .read_new(&table(), &BTreeSet::new())
            .expect("the new rows read");

        fs::remove_file(&db).expect(
            "OpenCode cannot delete or replace opencode.db while the island runs: the reader holds the file",
        );
    }

    #[test]
    fn a_week_without_activity_does_not_load_the_session_history() {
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
        let week = reader
            .read_week(week_start(), &table())
            .expect("the week reads");
        assert_eq!(week, OpenCodeRows::default());

        let new = reader
            .read_new(&table(), &BTreeSet::new())
            .expect("nothing happened this week");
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
    fn the_pre_week_query_uses_the_session_time_created_index() {
        let dir = TempDir::new("plan-history");
        let db = dir.db("opencode");
        let writer = create_fixture_db(&db, false);
        drop(writer);

        let plan = query_plan(&db, PRE_WEEK_ANSWERS, &[&0_i64, &0_i64]);
        eprintln!("k5d pre-week plan: {plan}");
        assert!(
            plan.contains("session_message_session_time_created_id_idx"),
            "the pre-week query does not use the session index: {plan}"
        );
    }

    #[test]
    fn pre_week_answers_on_a_forty_thousand_answer_session_read_in_under_two_seconds() {
        let dir = TempDir::new("plan-40k");
        let db = dir.db("opencode");
        let connection = create_fixture_db(&db, false);
        connection.execute_batch("begin").expect("the batch starts");
        insert_session(
            &connection,
            "long",
            ms("2026-08-01T00:00:00Z"),
            None,
            ms("2026-11-25T10:05:00Z"),
        );
        let start = ms("2026-08-01T00:00:00Z");
        let end = ms("2026-11-25T10:00:00Z");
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
        connection.execute_batch("commit;").expect("commits");
        drop(connection);

        let plan = query_plan(
            &db,
            PRE_WEEK_ANSWERS,
            &[&ms("2026-11-23T00:00:00Z"), &ms("2026-11-23T00:00:00Z")],
        );
        let connection = open_read_only(&db).expect("the fixture opens");
        let started = Instant::now();
        let pre_week = fetch_pre_week(
            &connection,
            PRE_WEEK_ANSWERS,
            &[&ms("2026-11-23T00:00:00Z"), &ms("2026-11-23T00:00:00Z")],
            &table(),
            |_, _| false,
        )
        .expect("pre-week read");
        let totals_time = started.elapsed();
        let started = Instant::now();
        let week = fetch_week_answers(&connection, ms("2026-11-23T00:00:00Z")).expect("week read");
        let week_time = started.elapsed();
        drop(connection);
        eprintln!(
            "k5d 40 000 answers: pre-week plan [{plan}], totals {totals_time:?} ({} aggregate entries, {} streamed rows held), week answers {week_time:?} ({} rows)",
            pre_week.history.len(),
            pre_week.streamed.len(),
            week.len(),
        );
        assert!(
            plan.contains("session_message_session_time_created_id_idx"),
            "on the big fixture the pre-week query abandoned the session index: {plan}"
        );
        assert_eq!(
            pre_week.history.len(),
            1,
            "one entry for the session's one model"
        );
        assert!(pre_week.streamed.is_empty(), "every answer is completed");
        let history = &pre_week.history[0];
        let counted = history.usage.input / 1_200;
        let week_count = week.iter().filter(|item| item.answer.is_some()).count() as u64;
        assert_eq!(
            counted + week_count,
            40_000,
            "every answer must sit either in the totals or in the individually read week"
        );
        let expected_cost = counted as f64 * 0.002;
        assert!(
            (history.reported_cost - expected_cost).abs() < 0.1,
            "{:?} against {counted} answers at $0.002",
            history.reported_cost,
        );
        assert!(
            (history.cost_usd - expected_cost).abs() < 0.1,
            "the stored cost must be the answers priced one by one: {:?} against {counted} answers at $0.002",
            history.cost_usd,
        );
        assert!(totals_time < Duration::from_secs(2), "{totals_time:?}");
        assert!(week_time < Duration::from_secs(2), "{week_time:?}");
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
