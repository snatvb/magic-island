mod answer_fields;
mod change_stamp;
mod connection_open;
mod floor;
mod locking;
mod mark_boundary;
mod performance;
mod query_plan;
mod read_new;
mod read_only;
mod week_read;
use super::{
    ANSWERS_AFTER, BUSY_TIMEOUT, OpenCodeReader, OpenCodeRows, WEEK_ANSWERS, change_stamp,
    open_read_only,
};
use crate::fixtures::{
    answer_data, create_fixture_db, insert_answer, insert_session, insert_session_with_totals,
};
use crate::{OpenCodeAnswer, OpenCodeSessionRow};
use chrono::{DateTime, Utc};
use magic_island_domain::session::SessionTotals;
use magic_island_pricing::TokenUsage;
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

fn since() -> DateTime<Utc> {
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
        aborted: false,
    }
}

fn message_ids(answers: &[OpenCodeAnswer]) -> Vec<&str> {
    answers
        .iter()
        .map(|answer| answer.message_id.as_str())
        .collect()
}
