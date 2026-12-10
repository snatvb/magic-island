use super::{OpenCodeAgent, OpenCodeSpec};
use crate::fixtures;
use crate::fixtures::{answer_data, create_fixture_db, insert_answer, insert_session};
use crate::{Liveness, ProcessProbe};
use chrono::{DateTime, TimeDelta, Utc};
use magic_island_core::agent::{
    Agent, AgentError, AgentSpec, ChangeKind, HistoryRequest, ReadWindow,
};
use magic_island_core::island::LEDGER_GRACE_SECONDS;
use magic_island_core::period::memory_floor;
use rusqlite::params;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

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

fn request() -> HistoryRequest {
    HistoryRequest {
        since: since(),
        cover: None,
    }
}

fn visited(db: &Path) -> (Result<bool, AgentError>, Vec<String>) {
    let spec = OpenCodeSpec::new(db.to_path_buf());
    let mut ids = Vec::new();
    let result = spec.history(request()).and_then(|mut history| {
        history
            .walk
            .visit_all(&mut |session| ids.push(session.id().to_string()))?;
        Ok(history.absent)
    });
    (result, ids)
}

#[test]
fn a_missing_db_is_empty_and_visits_nothing() {
    let dir = TempDir::new("missing-db");
    let (result, ids) = visited(&dir.db("absent"));
    assert_eq!(result, Ok(false));
    assert!(ids.is_empty());
}

#[test]
fn a_missing_db_is_not_absent() {
    let dir = TempDir::new("absent-flag");
    assert!(!OpenCodeAgent::new(dir.db("absent")).absent());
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
    assert_eq!(result, Ok(false));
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
    assert_eq!(result, Ok(false));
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

fn window_at(instant: &str) -> ReadWindow {
    let since = memory_floor(
        utc(instant) - TimeDelta::seconds(LEDGER_GRACE_SECONDS),
        &Utc,
    );
    ReadWindow {
        since,
        keep_from: since,
    }
}

fn poll(agent: &mut OpenCodeAgent, window: ReadWindow) {
    if agent.present() && !agent.unchanged() {
        agent.read_changes(Vec::new(), window);
    }
}

#[test]
fn the_db_filter_keeps_the_database_and_its_wal_by_name_and_folder() {
    let db = Path::new("C:\\data\\opencode\\opencode.db");
    let rows: [(ChangeKind, &str, bool); 8] = [
        (ChangeKind::Modify, "C:\\data\\opencode\\opencode.db", true),
        (
            ChangeKind::Modify,
            "C:\\data\\opencode\\opencode.db-wal",
            true,
        ),
        (
            ChangeKind::Modify,
            "C:\\data\\opencode\\settings.json",
            false,
        ),
        (
            ChangeKind::Modify,
            "C:\\data\\opencode\\opencode.db-shm",
            false,
        ),
        (ChangeKind::Other, "C:\\data\\opencode\\opencode.db", false),
        (ChangeKind::Modify, "C:\\data\\opencode\\OpenCode.DB", true),
        (
            ChangeKind::Modify,
            "C:\\data\\opencode\\OpenCode.DB-WAL",
            true,
        ),
        (ChangeKind::Modify, "C:\\other\\opencode.db", false),
    ];
    let filter = OpenCodeAgent::new(db.to_path_buf()).watch().filter;
    for (kind, path, expected) in rows {
        assert_eq!(filter(kind, Path::new(path)), expected, "{kind:?} {path}");
    }
}

#[test]
fn a_poll_of_an_unchanged_opencode_database_does_not_read_it() {
    let root = TempDir::new("opencode-poll-stamp");
    let db = root.path.join("opencode.db");
    let connection = fixtures::create_fixture_db(&db, false);
    let at = ms("2026-11-25T10:00:00Z");
    connection.execute_batch("begin").expect("the batch starts");
    for session in 0..50 {
        let id = format!("s{session}");
        fixtures::insert_session(&connection, &id, at, Some(at), at);
        for answer in 0..100 {
            fixtures::insert_answer(
                &connection,
                &format!("m{session}_{answer:03}"),
                &id,
                "assistant",
                at,
                at,
                &fixtures::answer_data(at, Some(at), "claude-opus-5-5", 1, 0),
            );
        }
    }
    connection
        .execute_batch("commit;")
        .expect("the batch commits");
    let mut agent = OpenCodeAgent::new(db.clone());
    let window = window_at("2026-11-25T10:05:00Z");
    agent.read_window(window).expect("the scan succeeds");

    for _ in 0..10 {
        if agent.unchanged() {
            break;
        }
        poll(&mut agent, window);
    }
    assert!(
        agent.unchanged(),
        "the change stamp of an untouched database must settle after a few polls"
    );

    let polls = 200;
    let warm_up_reads = agent.reads;
    for _ in 0..polls {
        poll(&mut agent, window);
    }
    assert!(!agent.warned, "a poll could not read the database");
    assert_eq!(
        agent.reads,
        warm_up_reads,
        "200 polls of an unchanged database consulted the reader {} times",
        agent.reads - warm_up_reads
    );

    let at = ms("2026-11-25T10:04:30Z");
    fixtures::insert_answer(
        &connection,
        "m_live",
        "s0",
        "assistant",
        at,
        at + 5,
        &fixtures::answer_data(at, Some(at + 5), "claude-opus-5-5", 1_000, 0),
    );
    poll(&mut agent, window);
    assert_eq!(
        agent.reads,
        warm_up_reads + 1,
        "a poll of a changed database did not consult the reader exactly once"
    );
    drop(connection);
}

#[test]
fn a_failing_read_warns_once_until_a_good_read() {
    let root = TempDir::new("opencode-warn");
    let db = root.db("opencode");
    fs::write(&db, "not a sqlite database").unwrap();
    let mut agent = OpenCodeAgent::new(db.clone());
    let window = window_at("2026-11-25T10:05:00Z");
    agent
        .read_window(window)
        .expect("the read reports no error");
    let warning = agent.take_warning().expect("the first failure warns");
    assert!(warning.starts_with("opencode: "), "{warning}");
    assert_eq!(agent.take_warning(), None);
    agent
        .read_window(window)
        .expect("the read reports no error");
    assert_eq!(agent.take_warning(), None);
    fs::remove_file(&db).unwrap();
    drop(fixtures::create_fixture_db(&db, false));
    agent
        .read_window(window)
        .expect("the read reports no error");
    assert_eq!(agent.take_warning(), None);
    fs::write(&db, "not a sqlite database").unwrap();
    agent
        .read_window(window)
        .expect("the read reports no error");
    assert!(
        agent
            .take_warning()
            .is_some_and(|warning| warning.starts_with("opencode: "))
    );
}

#[test]
fn the_db_is_one_unit_at_the_far_future_and_is_done_after_one_step() {
    let dir = TempDir::new("one-unit");
    let path = dir.db("one-unit");
    let connection = create_fixture_db(&path, false);
    let busy = ms("2026-11-25T10:00:00Z");
    insert_session(&connection, "s1", busy, None, busy);
    drop(connection);
    let mut history = OpenCodeSpec::new(path).history(request()).unwrap();
    assert_eq!(history.walk.next_modified(), Some(DateTime::<Utc>::MAX_UTC));
    history.walk.step(&mut |_| {}).unwrap();
    assert_eq!(history.walk.next_modified(), None);
}

type Answer = Arc<Mutex<Option<bool>>>;

fn answer(value: Option<bool>) -> Answer {
    Arc::new(Mutex::new(value))
}

fn live_agent(db: &Path, answer: &Answer) -> (OpenCodeAgent, Arc<AtomicUsize>) {
    let asks = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&asks);
    let answer = Arc::clone(answer);
    let probe: ProcessProbe = Arc::new(move || {
        counted.fetch_add(1, Ordering::SeqCst);
        *answer.lock().expect("the answer lock")
    });
    let agent = OpenCodeAgent::new(db.to_path_buf()).with_liveness(Liveness::new(Some(probe)));
    (agent, asks)
}

fn running_at(agent: &OpenCodeAgent, id: &str, now: &str) -> Option<DateTime<Utc>> {
    agent
        .sessions()
        .find(|session| session.id() == id)
        .and_then(|session| session.running_since(utc(now)))
}

#[test]
fn a_busy_session_ends_when_no_opencode_process_is_alive() {
    let busy = utc("2026-11-25T10:00:00Z");
    let cases = [
        (Some(false), None),
        (Some(true), Some(busy)),
        (None, Some(busy)),
    ];
    for (probe_answer, expected) in cases {
        let root = TempDir::new("opencode-liveness-table");
        let db = root.db("busy");
        let connection = fixtures::create_fixture_db(&db, false);
        fixtures::insert_session(
            &connection,
            "s1",
            ms("2026-11-25T10:00:00Z"),
            None,
            ms("2026-11-25T10:00:00Z"),
        );
        let (mut agent, _) = live_agent(&db, &answer(probe_answer));
        agent
            .read_window(window_at("2026-11-25T10:01:00Z"))
            .expect("the scan succeeds");
        assert_eq!(
            running_at(&agent, "s1", "2026-11-25T10:02:00Z"),
            expected,
            "process probe answered {probe_answer:?}"
        );
        drop(connection);
    }
}

#[test]
fn an_idle_session_never_asks_for_the_process_list() {
    let root = TempDir::new("opencode-liveness-idle");
    let db = root.db("idle");
    let connection = fixtures::create_fixture_db(&db, false);
    fixtures::insert_session(
        &connection,
        "s1",
        ms("2026-11-25T10:00:00Z"),
        Some(ms("2026-11-25T10:05:00Z")),
        ms("2026-11-25T10:05:00Z"),
    );
    let (mut agent, asks) = live_agent(&db, &answer(Some(false)));
    agent
        .read_window(window_at("2026-11-25T10:06:00Z"))
        .expect("the scan succeeds");
    assert_eq!(asks.load(Ordering::SeqCst), 0);
    drop(connection);
}

#[test]
fn two_busy_sessions_with_no_opencode_process_both_end_on_one_probe() {
    let root = TempDir::new("opencode-liveness-two");
    let db = root.db("two");
    let connection = fixtures::create_fixture_db(&db, false);
    for id in ["s1", "s2"] {
        fixtures::insert_session(
            &connection,
            id,
            ms("2026-11-25T10:00:00Z"),
            None,
            ms("2026-11-25T10:00:00Z"),
        );
    }
    let (mut agent, asks) = live_agent(&db, &answer(Some(false)));
    agent
        .read_window(window_at("2026-11-25T10:01:00Z"))
        .expect("the scan succeeds");
    assert_eq!(running_at(&agent, "s1", "2026-11-25T10:02:00Z"), None);
    assert_eq!(running_at(&agent, "s2", "2026-11-25T10:02:00Z"), None);
    assert_eq!(asks.load(Ordering::SeqCst), 1);
    drop(connection);
}

#[test]
fn a_session_that_starts_again_after_its_process_died_runs_again() {
    let root = TempDir::new("opencode-liveness-restart");
    let db = root.db("restart");
    let connection = fixtures::create_fixture_db(&db, false);
    fixtures::insert_session(
        &connection,
        "s1",
        ms("2026-11-25T10:00:00Z"),
        None,
        ms("2026-11-25T10:00:00Z"),
    );
    let answer = answer(Some(false));
    let (mut agent, _) = live_agent(&db, &answer);
    agent
        .read_window(window_at("2026-11-25T10:01:00Z"))
        .expect("the scan succeeds");
    assert_eq!(running_at(&agent, "s1", "2026-11-25T10:02:00Z"), None);

    *answer.lock().expect("the answer lock") = Some(true);
    thread::sleep(Duration::from_millis(2_100));
    connection
        .execute(
            "update session_v2 set time_busy = ?1, time_idle = null, time_updated = ?1 where id = 's1'",
            params![ms("2026-11-25T10:03:00Z")],
        )
        .expect("the session row updates");
    agent.read_changes(Vec::new(), window_at("2026-11-25T10:03:30Z"));
    assert_eq!(
        running_at(&agent, "s1", "2026-11-25T10:04:00Z"),
        Some(utc("2026-11-25T10:03:00Z"))
    );
    drop(connection);
}

#[test]
fn an_aborted_step_ends_the_busy_session_while_other_opencode_processes_live() {
    let root = TempDir::new("opencode-liveness-aborted");
    let db = root.db("aborted");
    let connection = fixtures::create_fixture_db(&db, false);
    let busy = ms("2026-11-25T10:00:00Z");
    let aborted = ms("2026-11-25T10:01:00Z");
    fixtures::insert_session(&connection, "s1", busy, None, busy);
    let data = format!(
        r#"{{"time":{{"created":{busy},"completed":{aborted}}},"model":{{"id":"m"}},"error":{{"type":"aborted"}}}}"#
    );
    insert_answer(&connection, "a1", "s1", "assistant", busy, aborted, &data);
    let (mut agent, asks) = live_agent(&db, &answer(Some(true)));
    agent
        .read_window(window_at("2026-11-25T10:02:00Z"))
        .expect("the scan succeeds");
    assert_eq!(running_at(&agent, "s1", "2026-11-25T10:03:00Z"), None);
    assert_eq!(asks.load(Ordering::SeqCst), 0);
    drop(connection);
}
