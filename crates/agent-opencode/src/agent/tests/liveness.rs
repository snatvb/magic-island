use super::{TempDir, fixtures, insert_answer, ms, utc, window_at};
use crate::agent::OpenCodeAgent;
use crate::{Liveness, ProcessProbe};
use chrono::{DateTime, Utc};
use magic_island_domain::agent::Agent;
use rusqlite::params;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

type Answer = Arc<Mutex<Option<bool>>>;

fn answer(value: Option<bool>) -> Answer {
    Arc::new(Mutex::new(value))
}

fn probe(answer: &Answer) -> (ProcessProbe, Arc<AtomicUsize>) {
    let asks = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&asks);
    let answer = Arc::clone(answer);
    let probe: ProcessProbe = Arc::new(move || {
        counted.fetch_add(1, Ordering::SeqCst);
        *answer.lock().expect("the answer lock")
    });
    (probe, asks)
}

fn live_agent(db: &Path, answer: &Answer) -> (OpenCodeAgent, Arc<AtomicUsize>) {
    let (probe, asks) = probe(answer);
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
    let (probe, _) = probe(&answer);
    let mut agent = OpenCodeAgent::new(db.clone())
        .with_liveness(Liveness::new(Some(probe)).with_probe_interval(Duration::ZERO));
    agent
        .read_window(window_at("2026-11-25T10:01:00Z"))
        .expect("the scan succeeds");
    assert_eq!(running_at(&agent, "s1", "2026-11-25T10:02:00Z"), None);

    *answer.lock().expect("the answer lock") = Some(true);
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

#[test]
fn a_busy_session_with_no_running_tool_stops_five_minutes_after_its_last_part() {
    let root = TempDir::new("opencode-quiet-part");
    let db = root.db("quiet");
    let connection = fixtures::create_fixture_db(&db, false);
    let busy = ms("2026-11-25T10:00:00Z");
    let last_part = ms("2026-11-25T10:02:00Z");
    fixtures::insert_session(&connection, "s1", busy, None, busy);
    let shell = r#"{"type":"tool","state":{"status":"completed"}}"#;
    fixtures::insert_part(
        &connection,
        &fixtures::FixturePart {
            message_id: "m1",
            session_id: "s1",
            ordinal: 0,
            kind: "tool",
            created: busy,
            updated: last_part,
            data: shell,
        },
    );
    let (mut agent, _) = live_agent(&db, &answer(Some(true)));
    agent
        .read_window(window_at("2026-11-25T10:03:00Z"))
        .expect("the scan succeeds");
    let running =
        ["2026-11-25T10:06:59Z", "2026-11-25T10:07:00Z"].map(|now| running_at(&agent, "s1", now));
    assert_eq!(running, [Some(utc("2026-11-25T10:00:00Z")), None]);
    drop(connection);
}
