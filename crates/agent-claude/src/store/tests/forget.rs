use super::*;

const BEFORE: &str = "2026-11-23T00:00:00.000Z";
const NOW: &str = "2026-11-25T06:20:00.000Z";

fn stamp(instant: &str) -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::parse_from_rfc3339(instant)
        .expect("valid timestamp")
        .with_timezone(&chrono::Utc)
}

fn dated_prompt(instant: &str) -> String {
    format!(
        r#"{{"type":"user","timestamp":"{instant}","message":{{"role":"user","content":"Go"}}}}"#
    )
}

fn dated_assistant(instant: &str, message_id: &str, stop_reason: &str, input: u64) -> String {
    format!(
        r#"{{"type":"assistant","timestamp":"{instant}","requestId":"req_1","message":{{"id":"{message_id}","model":"claude-opus-5-5","stop_reason":"{stop_reason}","usage":{{"input_tokens":{input},"output_tokens":0}}}}}}"#
    )
}

#[test]
fn forgets_a_session_from_before_the_week_and_keeps_a_current_one() {
    let root = TempRoot::new("forget-old-and-current");
    let old = root.write(
        "p/s1.jsonl",
        &joined(&[
            &dated_prompt("2026-11-20T10:00:00.000Z"),
            &dated_assistant("2026-11-20T10:00:01.000Z", "msg_old", "end_turn", 0),
        ]),
    );
    let current = root.write(
        "p/s2.jsonl",
        &joined(&[
            &dated_prompt("2026-11-25T06:00:00.000Z"),
            &dated_assistant("2026-11-25T06:00:01.000Z", "msg_new", "end_turn", 0),
        ]),
    );
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    ingest(&mut store, &old);
    ingest(&mut store, &current);

    assert_eq!(store.forget_inactive(stamp(BEFORE), stamp(NOW)), 1);
    let ids: Vec<&str> = store.sessions().map(|session| session.id()).collect();
    assert_eq!(ids, ["s2"]);
}

#[test]
fn keeps_a_session_active_exactly_at_the_week_start() {
    let root = TempRoot::new("forget-boundary-kept");
    let main = root.write(
        "p/s1.jsonl",
        &joined(&[
            &dated_prompt(BEFORE),
            &dated_assistant(BEFORE, "msg_edge", "end_turn", 0),
        ]),
    );
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    ingest(&mut store, &main);

    assert_eq!(store.forget_inactive(stamp(BEFORE), stamp(NOW)), 0);
    assert_eq!(store.sessions().count(), 1);
}

#[test]
fn forgets_a_session_one_second_before_the_week_start() {
    let root = TempRoot::new("forget-boundary-gone");
    let main = root.write(
        "p/s1.jsonl",
        &joined(&[
            &dated_prompt("2026-11-22T23:59:58.000Z"),
            &dated_assistant("2026-11-22T23:59:59.000Z", "msg_edge", "end_turn", 0),
        ]),
    );
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    ingest(&mut store, &main);

    assert_eq!(store.forget_inactive(stamp(BEFORE), stamp(NOW)), 1);
    assert_eq!(store.sessions().count(), 0);
}

#[test]
fn keeps_a_running_turn_from_before_the_week_start() {
    let root = TempRoot::new("forget-running");
    let main = root.write(
        "p/s1.jsonl",
        &joined(&[
            &dated_prompt("2026-11-22T23:55:00.000Z"),
            &dated_assistant("2026-11-22T23:58:00.000Z", "msg_run", "tool_use", 0),
        ]),
    );
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    ingest(&mut store, &main);

    assert_eq!(
        store.forget_inactive(stamp(BEFORE), stamp("2026-11-23T00:01:00.000Z")),
        0
    );
    assert_eq!(store.sessions().count(), 1);
}

#[test]
fn keeps_a_session_running_only_through_its_subagent() {
    let root = TempRoot::new("forget-subagent-running");
    let main = root.write(
        "p/s1.jsonl",
        &joined(&[
            &dated_prompt("2026-11-22T23:50:00.000Z"),
            &dated_assistant("2026-11-22T23:50:01.000Z", "msg_main", "end_turn", 0),
        ]),
    );
    let sub = root.write(
        "p/s1/subagents/a1.jsonl",
        &joined(&[
            &dated_prompt("2026-11-22T23:55:00.000Z"),
            &dated_assistant("2026-11-22T23:58:00.000Z", "msg_sub", "tool_use", 0),
        ]),
    );
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    ingest(&mut store, &main);
    ingest(&mut store, &sub);

    assert_eq!(
        store.forget_inactive(stamp(BEFORE), stamp("2026-11-23T00:01:00.000Z")),
        0
    );
    assert_eq!(store.sessions().count(), 1);
}

#[test]
fn forgets_a_turn_idle_for_ten_minutes() {
    let root = TempRoot::new("forget-idle-ten");
    let main = root.write(
        "p/s1.jsonl",
        &joined(&[
            &dated_prompt("2026-11-22T23:55:00.000Z"),
            &dated_assistant("2026-11-22T23:58:00.000Z", "msg_run", "tool_use", 0),
        ]),
    );
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    ingest(&mut store, &main);

    assert_eq!(
        store.forget_inactive(stamp(BEFORE), stamp("2026-11-23T00:20:00.000Z")),
        1
    );
    assert_eq!(store.sessions().count(), 0);
}

#[test]
fn forgets_a_session_with_only_a_title_line() {
    let root = TempRoot::new("forget-title-only");
    let main = root.write(
        "p/s1.jsonl",
        &joined(&[r#"{"type":"custom-title","customTitle":"T"}"#]),
    );
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    ingest(&mut store, &main);
    assert_eq!(store.sessions().count(), 1);

    assert_eq!(store.forget_inactive(stamp(BEFORE), stamp(NOW)), 1);
    assert_eq!(store.sessions().count(), 0);
}

#[test]
fn a_forgotten_sessions_files_are_read_from_the_start_again() {
    let root = TempRoot::new("forget-subagent-reread");
    let main = root.write(
        "p/s1.jsonl",
        &joined(&[
            &dated_prompt("2026-11-20T10:00:00.000Z"),
            &dated_assistant("2026-11-20T10:00:01.000Z", "msg_main", "end_turn", 0),
        ]),
    );
    let sub = root.write(
        "p/s1/subagents/a.jsonl",
        &joined(&[
            &dated_assistant("2026-11-20T10:00:02.000Z", "msg_a1", "end_turn", 0),
            &dated_assistant("2026-11-20T10:00:03.000Z", "msg_a2", "end_turn", 0),
        ]),
    );
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    ingest(&mut store, &main);
    ingest(&mut store, &sub);
    assert_eq!(store.forget_inactive(stamp(BEFORE), stamp(NOW)), 1);

    let before = store.stats().lines;
    assert!(ingest(&mut store, &sub));
    assert_eq!(store.stats().lines, before + 2);
}

#[test]
fn a_forgotten_session_releases_its_responses() {
    let root = TempRoot::new("forget-ownership");
    let old = root.write(
        "p/s1.jsonl",
        &joined(&[&dated_assistant(
            "2026-11-20T10:00:00.000Z",
            "msg_1",
            "end_turn",
            1_000_000,
        )]),
    );
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    ingest(&mut store, &old);
    assert_eq!(store.forget_inactive(stamp(BEFORE), stamp(NOW)), 1);

    let fresh = root.write(
        "p/s3.jsonl",
        &joined(&[&dated_assistant(
            "2026-11-25T06:00:00.000Z",
            "msg_1",
            "end_turn",
            1_000_000,
        )]),
    );
    ingest(&mut store, &fresh);
    assert_eq!(main_session(&store, "s3").message_count(), 1);
}

#[test]
fn a_forgotten_session_returns_with_its_whole_file_re_read() {
    let root = TempRoot::new("forget-return");
    let main = root.write(
        "p/s1.jsonl",
        &joined(&[
            &dated_prompt("2026-11-20T10:00:00.000Z"),
            &dated_assistant("2026-11-20T10:00:01.000Z", "msg_1", "end_turn", 1_000_000),
        ]),
    );
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    ingest(&mut store, &main);
    assert_eq!(store.forget_inactive(stamp(BEFORE), stamp(NOW)), 1);
    assert_eq!(store.sessions().count(), 0);

    root.append(
        "p/s1.jsonl",
        &format!(
            "{}\n",
            dated_assistant("2026-11-25T06:10:00.000Z", "msg_2", "end_turn", 1_000_000)
        ),
    );
    assert!(ingest(&mut store, &main));
    let session = main_session(&store, "s1");
    assert_eq!(session.message_count(), 2);
    let prices = magic_island_pricing::PriceTable::embedded();
    let cost = session.cost_between(&prices, stamp(BEFORE), stamp(NOW));
    assert!(within(cost, 4.0), "{cost:?}");
}

#[test]
fn nothing_is_forgotten_when_all_sessions_are_current() {
    let root = TempRoot::new("forget-nothing");
    let s1 = root.write(
        "p/s1.jsonl",
        &joined(&[
            &dated_prompt("2026-11-25T06:00:00.000Z"),
            &dated_assistant("2026-11-25T06:00:01.000Z", "msg_a", "end_turn", 0),
        ]),
    );
    let s2 = root.write(
        "p/s2.jsonl",
        &joined(&[&dated_assistant(
            "2026-11-25T06:05:00.000Z",
            "msg_b",
            "end_turn",
            0,
        )]),
    );
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    ingest(&mut store, &s1);
    ingest(&mut store, &s2);

    assert_eq!(store.forget_inactive(stamp(BEFORE), stamp(NOW)), 0);
    assert_eq!(store.sessions().count(), 2);
}

#[test]
fn a_second_forget_finds_nothing_more() {
    let root = TempRoot::new("forget-twice");
    let old = root.write(
        "p/s1.jsonl",
        &joined(&[&dated_assistant(
            "2026-11-20T10:00:00.000Z",
            "msg_old",
            "end_turn",
            0,
        )]),
    );
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    ingest(&mut store, &old);
    assert_eq!(store.forget_inactive(stamp(BEFORE), stamp(NOW)), 1);
    assert_eq!(store.forget_inactive(stamp(BEFORE), stamp(NOW)), 0);
}

#[test]
fn forgetting_releases_the_interning_and_the_next_index_is_new() {
    let root = TempRoot::new("forget-interning");
    let old = root.write(
        "p/s1.jsonl",
        &joined(&[&dated_assistant(
            "2026-11-20T10:00:00.000Z",
            "msg_old",
            "end_turn",
            0,
        )]),
    );
    let current = root.write(
        "p/s2.jsonl",
        &joined(&[&dated_assistant(
            "2026-11-25T06:00:00.000Z",
            "msg_new",
            "end_turn",
            0,
        )]),
    );
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    ingest(&mut store, &old);
    ingest(&mut store, &current);
    assert_eq!(store.interned_count(), 2);

    assert_eq!(store.forget_inactive(stamp(BEFORE), stamp(NOW)), 1);
    assert_eq!(store.interned_count(), 1);
    assert!(store.interned_id_is_empty(0));

    assert!(ingest(&mut store, &old));
    assert_eq!(store.interned_count(), 2);
    assert!(store.interned_id_is_empty(0));
}
