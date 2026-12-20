use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{DateTime, Utc};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags, params};

use crate::{OpenCodeAnswer, OpenCodeSessionRow, parse_answer, parse_session_model};
use magic_island_domain::session::SessionTotals;

const SESSIONS_SINCE: &str = "select id, parent_id, directory, title, time_busy, time_idle, time_updated, cost, model from session_v2 where time_updated >= ?1";
const WEEK_ANSWERS: &str = "select id, session_id, time_created, time_updated, data from session_message where type = 'assistant' and time_created >= ?1";
const ANSWERS_AFTER: &str = "select id, session_id, time_created, time_updated, data from session_message where time_created >= ?1 and type = 'assistant' and time_updated >= ?2";
pub const BUSY_TIMEOUT: Duration = Duration::from_secs(1);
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
    read_once: bool,
    busy_timeout: Duration,
    since: i64,
    session_updated: Option<i64>,
    answer_updated: Option<i64>,
    newest_created: Option<i64>,
    streaming: BTreeMap<(String, String), i64>,
}

pub fn open_read_only(path: &Path, busy_timeout: Duration) -> rusqlite::Result<Connection> {
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    connection.busy_timeout(busy_timeout)?;
    Ok(connection)
}

impl OpenCodeReader {
    pub fn new(path: PathBuf, since: DateTime<Utc>) -> OpenCodeReader {
        OpenCodeReader {
            path,
            read_once: false,
            busy_timeout: BUSY_TIMEOUT,
            since: since.timestamp_millis(),
            session_updated: None,
            answer_updated: None,
            newest_created: None,
            streaming: BTreeMap::new(),
        }
    }

    pub fn with_busy_timeout(mut self, busy_timeout: Duration) -> OpenCodeReader {
        self.busy_timeout = busy_timeout;
        self
    }

    pub fn read_since(&mut self, since: DateTime<Utc>) -> rusqlite::Result<OpenCodeRows> {
        self.read_since_from(since.timestamp_millis())
    }

    pub fn read_new(&mut self) -> rusqlite::Result<OpenCodeRows> {
        if !self.read_once {
            return self.read_since_from(self.since);
        }
        let floor = self.floor();
        let session_from = self.session_updated.unwrap_or(self.since);
        let answer_from = self.answer_updated.unwrap_or(self.since);
        let connection = open_read_only(&self.path, self.busy_timeout)?;
        let sessions = fetch_sessions(&connection, session_from)?;
        let answers = fetch_new_answers(&connection, floor, answer_from)?;
        drop(connection);
        self.remember(&sessions, &answers);
        Ok(OpenCodeRows {
            sessions: sessions.into_iter().map(|(row, _)| row).collect(),
            answers: answers.into_iter().filter_map(|item| item.answer).collect(),
        })
    }

    fn read_since_from(&mut self, from: i64) -> rusqlite::Result<OpenCodeRows> {
        let connection = open_read_only(&self.path, self.busy_timeout)?;
        let sessions = fetch_sessions(&connection, from)?;
        let answers = fetch_week_answers(&connection, from)?;
        drop(connection);
        self.remember(&sessions, &answers);
        self.read_once = true;
        self.since = from;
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
        streaming.or(self.newest_created).unwrap_or(self.since)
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
    let data = row.get_ref(4)?;
    let (Some(id), Some(session_id), Some(created), Some(updated)) =
        (id, session_id, created, updated)
    else {
        return Ok(None);
    };
    let answer = match data {
        ValueRef::Text(data) => parse_answer(&session_id, &id, data),
        _ => None,
    };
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

#[cfg(test)]
mod tests;
