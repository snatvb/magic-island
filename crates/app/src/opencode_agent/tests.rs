use super::OpenCodeSpec;
use crate::opencode_source::fixtures::{
    answer_data, create_fixture_db, insert_answer, insert_session,
};
use chrono::{DateTime, Utc};
use magic_island_core::agent::{AgentError, AgentSpec, History};
use rusqlite::params;
use std::fs;
use std::path::{Path, PathBuf};

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(name: &str) -> TempDir {
        let path = std::env::temp_dir().join(format!(
            "magic-island-oc-agent-{name}-{}",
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

fn since() -> DateTime<Utc> {
    utc("2026-11-23T00:00:00Z")
}

fn visited(db: &Path) -> (Result<History, AgentError>, Vec<String>) {
    let spec = OpenCodeSpec::new(db.to_path_buf());
    let mut ids = Vec::new();
    let result = spec.history(since(), &mut |session| ids.push(session.id().to_string()));
    (result, ids)
}

#[test]
fn a_missing_db_is_empty_and_visits_nothing() {
    let dir = TempDir::new("missing-db");
    let (result, ids) = visited(&dir.db("absent"));
    assert_eq!(result, Ok(History::default()));
    assert!(ids.is_empty());
}

#[test]
fn a_parent_session_with_an_answer_is_visited_once() {
    let dir = TempDir::new("parent-answer");
    let path = dir.db("parent");
    let connection = create_fixture_db(&path, false);
    let busy = ms("2026-11-25T10:00:00Z");
    insert_session(&connection, "s1", busy, None, busy);
    let created = ms("2026-11-25T10:01:00Z");
    insert_answer(
        &connection,
        "m1",
        "s1",
        "assistant",
        created,
        created,
        &answer_data(created, Some(created + 5_000), "claude-opus-5-5", 10, 20),
    );
    drop(connection);
    let (result, ids) = visited(&path);
    assert_eq!(result, Ok(History::default()));
    assert_eq!(ids, vec!["s1"]);
}

#[test]
fn a_child_session_is_absorbed_by_its_parent_in_the_db() {
    let dir = TempDir::new("child-session");
    let path = dir.db("child");
    let connection = create_fixture_db(&path, false);
    let busy = ms("2026-11-25T10:00:00Z");
    insert_session(&connection, "p1", busy, None, busy);
    connection
        .execute(
            "insert into session_v2 (id, parent_id, time_busy, time_updated) values ('c1', 'p1', ?1, ?1)",
            params![busy],
        )
        .expect("the child session row inserts");
    drop(connection);
    let (result, ids) = visited(&path);
    assert_eq!(result, Ok(History::default()));
    assert_eq!(ids, vec!["p1"]);
}

#[test]
fn a_file_that_is_not_a_sqlite_db_is_an_error() {
    let dir = TempDir::new("not-a-db");
    let path = dir.db("text");
    fs::write(&path, "not a sqlite database").unwrap();
    let (result, ids) = visited(&path);
    assert!(result.is_err());
    assert!(ids.is_empty());
}
