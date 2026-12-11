use super::*;

#[test]
fn a_busy_child_keeps_its_title_whether_it_arrives_before_or_after_its_parent() {
    let now = stamp("2025-12-02T10:06:40.000Z");
    let busy = Some(now - chrono::TimeDelta::seconds(5));
    let parent = row("ses_p", None, None, Some("main"), busy, None);
    let early = row("ses_a", None, None, Some("early child"), busy, None);
    let early_linked = row(
        "ses_a",
        Some("ses_p"),
        None,
        Some("early child"),
        busy,
        None,
    );
    let late = row("ses_b", Some("ses_p"), None, Some("late child"), busy, None);
    let mut store = OpenCodeStore::default();
    store.apply_session(early);
    store.apply_session(parent);
    store.apply_session(early_linked);
    store.apply_session(late);
    let names: Vec<String> = session(&store, "ses_p")
        .running_sub_sessions(now)
        .into_iter()
        .map(|sub_session| sub_session.name)
        .collect();
    assert_eq!(names, ["early child", "late child"]);
}

#[test]
fn session_busy_without_idle_is_running() {
    let mut store = OpenCodeStore::default();
    store.apply_session(row("s1", None, None, None, Some(at(10, 0)), None));
    let session = session(&store, "s1");
    assert_eq!(session.provider(), Provider::OpenCode);
    assert_eq!(session.turn().running_since(at(10, 4)), Some(at(10, 0)));
}

#[test]
fn session_busy_and_idle_is_not_running() {
    let mut store = OpenCodeStore::default();
    store.apply_session(row(
        "s1",
        None,
        None,
        None,
        Some(at(10, 0)),
        Some(at(10, 5)),
    ));
    let session = session(&store, "s1");
    assert_eq!(session.turn().running_since(at(10, 8)), None);
    assert_eq!(session.turn().last_activity(), Some(at(10, 5)));
}

#[test]
fn a_run_that_ends_in_the_same_millisecond_it_started_is_not_running() {
    let mut store = OpenCodeStore::default();
    store.apply_session(row(
        "s1",
        None,
        None,
        None,
        Some(at(10, 0)),
        Some(at(10, 0)),
    ));
    let session = session(&store, "s1");
    assert_eq!(session.turn().running_since(at(10, 1)), None);
}

#[test]
fn newer_busy_reopens_the_turn_at_its_own_time() {
    let mut store = OpenCodeStore::default();
    store.apply_session(row(
        "s1",
        None,
        None,
        None,
        Some(at(10, 0)),
        Some(at(10, 5)),
    ));
    store.apply_session(row("s1", None, None, None, Some(at(10, 10)), None));
    let session = session(&store, "s1");
    assert_eq!(session.turn().running_since(at(10, 14)), Some(at(10, 10)));
}

#[test]
fn child_busy_row_keeps_the_parent_running() {
    let mut store = OpenCodeStore::default();
    store.apply_session(row(
        "p1",
        None,
        None,
        None,
        Some(at(9, 50)),
        Some(at(9, 55)),
    ));
    store.apply_session(row("c1", Some("p1"), None, None, Some(at(10, 0)), None));
    let parent = session(&store, "p1");
    assert_eq!(parent.running_since(at(10, 4)), Some(at(10, 0)));
}

#[test]
fn child_idle_row_stops_the_parent() {
    let mut store = OpenCodeStore::default();
    store.apply_session(row("c1", Some("p1"), None, None, Some(at(10, 0)), None));
    assert_eq!(
        session(&store, "p1").running_since(at(10, 3)),
        Some(at(10, 0))
    );
    store.apply_session(row(
        "c1",
        Some("p1"),
        None,
        None,
        Some(at(10, 0)),
        Some(at(10, 5)),
    ));
    let parent = session(&store, "p1");
    assert_eq!(parent.running_since(at(10, 8)), None);
    assert_eq!(parent.last_activity(), Some(at(10, 5)));
}

#[test]
fn newer_child_busy_restarts_its_run() {
    let mut store = OpenCodeStore::default();
    store.apply_session(row(
        "c1",
        Some("p1"),
        None,
        None,
        Some(at(10, 0)),
        Some(at(10, 5)),
    ));
    store.apply_session(row("c1", Some("p1"), None, None, Some(at(10, 10)), None));
    let parent = session(&store, "p1");
    assert_eq!(parent.running_since(at(10, 14)), Some(at(10, 10)));
}

#[test]
fn child_answers_keep_a_waiting_parent_turn_running_past_ten_minutes() {
    let mut store = OpenCodeStore::default();
    store.apply_session(row("p1", None, None, None, Some(at(10, 0)), None));
    store.apply_session(row("c1", Some("p1"), None, None, Some(at(10, 1)), None));
    for (minute, id) in [(8, "m1"), (16, "m2")] {
        store.apply_answer(OpenCodeAnswer {
            at: at(10, minute),
            ..answer("c1", id, "gateway/qwen3.8-flash-next", usage(1, 1), 0.0)
        });
    }
    let parent = session(&store, "p1");
    assert_eq!(parent.turn().running_since(at(10, 20)), Some(at(10, 0)));
}

#[test]
fn child_answers_never_open_the_parents_main_turn() {
    let mut store = OpenCodeStore::default();
    store.apply_session(row("c1", Some("p1"), None, None, None, None));
    store.apply_answer(answer(
        "c1",
        "m1",
        "gateway/qwen3.8-flash-next",
        usage(100, 20),
        0.5,
    ));
    let parent = session(&store, "p1");
    assert_eq!(parent.message_count(), 1);
    assert_eq!(parent.turn().running_since(at(10, 1)), None);
    assert_eq!(parent.last_activity(), Some(at(10, 0)));
}

#[test]
fn a_busy_opencode_session_with_a_running_tool_stays_running_through_a_quiet_gap_of_more_than_ten_minutes()
 {
    let mut store = OpenCodeStore::default();
    store.apply_session(row("s1", None, None, None, Some(at(10, 0)), None));
    store.apply_activity(tool_runs("s1"));
    store.apply_answer(answer("s1", "a1", "gateway/m", usage(0, 10), 0.1));
    let session = session(&store, "s1");
    assert_eq!(
        session.running_since(at(10, 11)),
        Some(at(10, 0)),
        "the row says busy with no idle, yet after 10 quiet minutes the island shows it idle"
    );
}

#[test]
fn a_row_and_a_late_answer_in_one_read_leave_the_busy_session_running() {
    let mut store = OpenCodeStore::default();
    store.apply_session(row("s1", None, None, None, Some(at(10, 0)), None));
    store.apply_activity(tool_runs("s1"));
    store.apply_answer(answer("s1", "a1", "gateway/m", usage(0, 10), 0.1));
    store.apply_session(row("s1", None, None, None, Some(at(10, 0)), None));
    store.apply_answer(answer("s1", "a2", "gateway/m", usage(0, 10), 0.1));
    let after_first_read = session(&store, "s1").running_since(at(10, 12));
    store.apply_session(row("s1", None, None, None, Some(at(10, 0)), None));
    store.apply_answer(OpenCodeAnswer {
        at: at(10, 12),
        ..answer("s1", "a2", "gateway/m", usage(0, 20), 0.1)
    });
    let after_second_read = session(&store, "s1").running_since(at(10, 12));
    assert_eq!(
        (after_first_read, after_second_read),
        (Some(at(10, 0)), Some(at(10, 0))),
        "the read order (rows, then answers) closes the busy turn for one read cycle"
    );
}

#[test]
fn a_busy_child_row_with_a_running_tool_keeps_the_parent_running_through_a_twenty_minute_quiet_gap()
{
    let mut store = OpenCodeStore::default();
    store.apply_session(row(
        "p1",
        None,
        None,
        None,
        Some(at(10, 0)),
        Some(at(10, 0)),
    ));
    store.apply_session(row("c1", Some("p1"), None, None, Some(at(10, 1)), None));
    store.apply_activity(tool_runs("c1"));
    store.apply_session(row("c1", Some("p1"), None, None, Some(at(10, 1)), None));
    let parent = session(&store, "p1");
    assert_eq!(
        parent.running_since(at(10, 21)),
        Some(at(10, 1)),
        "the child row is busy with no idle, yet a quiet gap stops the parent"
    );
}

#[test]
fn an_aborted_answer_ends_the_busy_run_until_a_newer_busy() {
    let mut store = OpenCodeStore::default();
    let busy_row = row("s1", None, None, None, Some(at(10, 0)), None);
    store.apply_session(busy_row.clone());
    store.apply_answer(OpenCodeAnswer {
        completed: Some(at(10, 2)),
        aborted: true,
        ..answer("s1", "a1", "gateway/m", usage(0, 10), 0.0)
    });
    let after_abort = session(&store, "s1").running_since(at(10, 5));
    store.apply_session(busy_row);
    let after_same_row = session(&store, "s1").running_since(at(10, 5));
    store.apply_session(row("s1", None, None, None, Some(at(10, 10)), None));
    let after_newer_busy = session(&store, "s1").running_since(at(10, 14));
    assert_eq!(
        (after_abort, after_same_row, after_newer_busy),
        (None, None, Some(at(10, 10)))
    );
    assert_eq!(session(&store, "s1").last_activity(), Some(at(10, 10)));
}

#[test]
fn a_busy_run_quiet_past_its_limit_stops_unless_a_tool_runs_and_wakes_on_new_parts() {
    let quiet = at(10, 0) + crate::QUIET_LIMIT;
    let cases = [
        (false, None, None),
        (false, Some(quiet), Some(at(10, 0))),
        (true, None, Some(at(10, 0))),
    ];
    for (tool_running, new_part, expected) in cases {
        let mut store = OpenCodeStore::default();
        store.apply_session(row("s1", None, None, None, Some(at(10, 0)), None));
        store.apply_activity(OpenCodeActivity {
            session_id: "s1".to_string(),
            last_part: new_part,
            tool_running,
        });
        assert_eq!(
            session(&store, "s1").running_since(quiet + chrono::TimeDelta::seconds(1)),
            expected,
            "tool running {tool_running}, new part {new_part:?}"
        );
    }
}
