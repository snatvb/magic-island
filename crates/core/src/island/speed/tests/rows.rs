use crate::claude::SessionLog;
use crate::claude::record::ClaudeRecord;
use crate::island::fixtures::{
    answer_at, child_of_parent, link, linked, push, push_subagent, running_with_output, snapshot,
    snapshot_with_windows, utc, within,
};
use crate::island::*;
use crate::settings::SpeedWindow;

#[test]
fn the_row_window_decides_whether_an_answer_three_minutes_ago_still_gives_a_row_a_speed() {
    let now = utc("2026-12-02T12:00:00Z");
    let answered = || {
        running_with_output(
            Provider::Claude,
            "slow",
            now - TimeDelta::minutes(4),
            now - TimeDelta::minutes(3),
            2_000,
        )
    };
    let five_minutes = snapshot_with_windows(
        &[answered()],
        &[],
        "2026-12-02T12:00:00Z",
        0,
        SpeedWindows {
            island: SpeedWindow::M1,
            row: SpeedWindow::M5,
        },
    );
    assert!(
        five_minutes.rows[0].tokens_per_second.is_some(),
        "a 5 m row window must still count the answer that ended 3 minutes ago"
    );
    let two_minutes = snapshot_with_windows(
        &[answered()],
        &[],
        "2026-12-02T12:00:00Z",
        0,
        SpeedWindows {
            island: SpeedWindow::M1,
            row: SpeedWindow::M2,
        },
    );
    assert_eq!(
        two_minutes.rows[0].tokens_per_second, None,
        "a 2 m row window must forget the answer that ended 3 minutes ago"
    );
}

#[test]
fn a_running_row_reports_its_tokens_per_second_and_an_idle_row_reports_none() {
    let now = utc("2026-12-02T12:00:00Z");
    let live = running_with_output(
        Provider::Claude,
        "live",
        now - TimeDelta::seconds(70),
        now - TimeDelta::seconds(10),
        1_200,
    );
    let idle = {
        let mut session = Session::new(Provider::Claude, "idle".to_string());
        let mut session_log = SessionLog::default();
        push(
            &mut session,
            &mut session_log,
            [
                ClaudeRecord::Prompt {
                    at: now - TimeDelta::seconds(40),
                },
                answer_at(now - TimeDelta::seconds(20), "msg_1", true, 1_200),
            ],
        );
        session
    };
    let snapshot = snapshot(&[live, idle], &[], "2026-12-02T12:00:00Z", 0);
    assert_eq!(snapshot.rows.len(), 2);
    assert!(snapshot.rows[0].running_since.is_some());
    assert!(within(
        snapshot.rows[0].tokens_per_second.unwrap_or_default(),
        20.0
    ));
    assert_eq!(snapshot.rows[1].tokens_per_second, None);
}

#[test]
fn a_thread_row_aggregates_its_members_and_a_child_row_keeps_its_own_speed() {
    let now = utc("2026-12-02T12:00:00Z");
    let parent = running_with_output(
        Provider::Claude,
        "parent",
        now - TimeDelta::seconds(70),
        now - TimeDelta::seconds(10),
        1_200,
    );
    let child = running_with_output(
        Provider::OpenCode,
        "ses_child",
        now - TimeDelta::seconds(40),
        now - TimeDelta::seconds(10),
        300,
    );
    let snapshot = linked(&[parent, child], &child_of_parent(), "2026-12-02T12:00:00Z");
    let row = &snapshot.rows[0];
    assert!(within(
        row.tokens_per_second.unwrap_or_default(),
        1_500.0 * 1_000.0 / 90_000.0
    ));
    assert_eq!(row.children.len(), 1);
    assert!(within(
        row.children[0].tokens_per_second.unwrap_or_default(),
        10.0
    ));
}

#[test]
fn combined_adds_the_speed_of_each_running_row_and_the_throughput_stays_separate() {
    let now = utc("2026-12-02T12:00:00Z");
    let first = running_with_output(
        Provider::Claude,
        "a",
        now - TimeDelta::seconds(90),
        now - TimeDelta::seconds(30),
        1_200,
    );
    let second = running_with_output(
        Provider::OpenCode,
        "b",
        now - TimeDelta::seconds(165),
        now - TimeDelta::seconds(45),
        600,
    );
    let snapshot = snapshot(&[first, second], &[], "2026-12-02T12:00:00Z", 0);
    assert!(
        within(snapshot.live_tokens_per_second.unwrap_or_default(), 11.25),
        "the minute holds 30 s of the first answer and 15 s of the second: {:?}",
        snapshot.live_tokens_per_second
    );
    assert!(within(snapshot.combined.unwrap_or_default(), 25.0));
}

#[test]
fn combined_counts_sessions_hidden_below_the_eight_rows() {
    let now = utc("2026-12-02T12:00:00Z");
    let sessions: Vec<Session> = (0..10)
        .map(|n| {
            running_with_output(
                Provider::Claude,
                &format!("s{n}"),
                now - TimeDelta::seconds(70),
                now - TimeDelta::seconds(10),
                600,
            )
        })
        .collect();
    let snapshot = snapshot(&sessions, &[], "2026-12-02T12:00:00Z", 0);
    assert_eq!(snapshot.rows.len(), MAX_ROWS);
    assert!(
        within(snapshot.combined.unwrap_or_default(), 100.0),
        "ten running sessions at 10 t/s each must add to 100: {:?}",
        snapshot.combined
    );
}

#[test]
fn combined_counts_each_thread_member_once_by_its_own_speed() {
    let now = utc("2026-12-02T12:00:00Z");
    let parent = running_with_output(
        Provider::Claude,
        "parent",
        now - TimeDelta::seconds(70),
        now - TimeDelta::seconds(10),
        1_200,
    );
    let child = running_with_output(
        Provider::OpenCode,
        "ses_child",
        now - TimeDelta::seconds(40),
        now - TimeDelta::seconds(10),
        300,
    );
    let snapshot = linked(&[parent, child], &child_of_parent(), "2026-12-02T12:00:00Z");
    assert_eq!(snapshot.rows[0].children.len(), 1);
    assert!(
        within(snapshot.combined.unwrap_or_default(), 30.0),
        "the parent's own 20 t/s and the child's own 10 t/s must both count once: {:?}",
        snapshot.combined
    );
}

#[test]
fn combined_adds_the_own_speeds_of_a_thread_parent_and_its_two_running_children() {
    let now = utc("2026-12-02T12:00:00Z");
    let parent = running_with_output(
        Provider::Claude,
        "parent",
        now - TimeDelta::seconds(90),
        now - TimeDelta::seconds(30),
        1_200,
    );
    let first = running_with_output(
        Provider::OpenCode,
        "ses_a",
        now - TimeDelta::seconds(100),
        now - TimeDelta::seconds(40),
        600,
    );
    let second = running_with_output(
        Provider::OpenCode,
        "ses_b",
        now - TimeDelta::seconds(70),
        now - TimeDelta::seconds(40),
        300,
    );
    let links = [
        link((Provider::OpenCode, "ses_a"), (Provider::Claude, "parent")),
        link((Provider::OpenCode, "ses_b"), (Provider::Claude, "parent")),
    ];
    let snapshot = linked(&[parent, first, second], &links, "2026-12-02T12:00:00Z");
    assert_eq!(snapshot.rows.len(), 1);
    assert_eq!(snapshot.rows[0].children.len(), 2);
    assert!(
        within(snapshot.combined.unwrap_or_default(), 40.0),
        "20 t/s of the parent, 10 t/s of each child must add to 40: {:?}",
        snapshot.combined
    );
}

#[test]
fn combined_ignores_an_idle_root_and_counts_only_the_running_child() {
    let now = utc("2026-12-02T12:00:00Z");
    let root = {
        let mut session = Session::new(Provider::Claude, "parent".to_string());
        let mut session_log = SessionLog::default();
        push(
            &mut session,
            &mut session_log,
            [
                ClaudeRecord::Prompt {
                    at: now - TimeDelta::minutes(2),
                },
                answer_at(now - TimeDelta::minutes(1), "msg_1", true, 1_200),
            ],
        );
        session
    };
    let child = running_with_output(
        Provider::OpenCode,
        "ses_child",
        now - TimeDelta::seconds(40),
        now - TimeDelta::seconds(10),
        300,
    );
    let snapshot = linked(&[root, child], &child_of_parent(), "2026-12-02T12:00:00Z");
    assert_eq!(snapshot.rows.len(), 1);
    assert!(
        within(snapshot.combined.unwrap_or_default(), 10.0),
        "only the running child's own 10 t/s counts: {:?}",
        snapshot.combined
    );
}

#[test]
fn combined_adds_the_subagents_own_speed_and_the_parents_speed_from_its_main_stream() {
    let now = utc("2026-12-02T12:00:00Z");
    let mut parent = running_with_output(
        Provider::Claude,
        "parent",
        now - TimeDelta::seconds(70),
        now - TimeDelta::seconds(10),
        1_200,
    );
    let mut parent_log = SessionLog::default();
    push_subagent(
        &mut parent,
        &mut parent_log,
        "agent-a1",
        [
            ClaudeRecord::Prompt {
                at: now - TimeDelta::seconds(50),
            },
            answer_at(now - TimeDelta::seconds(20), "msg_sub", false, 300),
        ],
    );
    let snapshot = snapshot(&[parent], &[], "2026-12-02T12:00:00Z", 0);
    assert!(
        within(snapshot.combined.unwrap_or_default(), 30.0),
        "the main stream's own 20 t/s and the subagent stream's own 10 t/s must both count: {:?}",
        snapshot.combined
    );
    assert!(within(
        snapshot.rows[0].tokens_per_second.unwrap_or_default(),
        1_500.0 * 1_000.0 / 90_000.0
    ));
    let children = &snapshot.rows[0].children;
    assert_eq!(children.len(), 1);
    assert!(within(
        children[0].tokens_per_second.unwrap_or_default(),
        10.0
    ));
}

#[test]
fn combined_keeps_each_running_agents_run_speed_when_its_last_answer_left_the_window() {
    let now = utc("2026-12-02T12:00:00Z");
    let mut parent = running_with_output(
        Provider::Claude,
        "parent",
        now - TimeDelta::seconds(70),
        now - TimeDelta::seconds(10),
        1_200,
    );
    let mut parent_log = SessionLog::default();
    push_subagent(
        &mut parent,
        &mut parent_log,
        "agent-a1",
        [
            ClaudeRecord::Prompt {
                at: now - TimeDelta::seconds(50),
            },
            answer_at(now - TimeDelta::seconds(20), "msg_sub", false, 300),
        ],
    );
    let windows = SpeedWindows {
        island: SpeedWindow::S5,
        row: SpeedWindow::M5,
    };
    let snapshot = snapshot_with_windows(&[parent], &[], "2026-12-02T12:00:00Z", 0, windows);
    assert!(
        within(snapshot.combined.unwrap_or_default(), 30.0),
        "both agents still run and answered inside the 5 m row window, so their own 20 \
         and 10 t/s since they started must add up: {:?}",
        snapshot.combined
    );
}

#[test]
fn combined_drops_the_run_speed_of_an_agent_idle_past_the_row_window() {
    let now = utc("2026-12-02T12:00:00Z");
    let waiter = |idle: TimeDelta| {
        running_with_output(
            Provider::Claude,
            "waiter",
            now - idle - TimeDelta::seconds(60),
            now - idle,
            3_000,
        )
    };
    let windows = SpeedWindows {
        island: SpeedWindow::M1,
        row: SpeedWindow::M5,
    };
    let waiting = snapshot_with_windows(
        &[waiter(TimeDelta::seconds(90))],
        &[],
        "2026-12-02T12:00:00Z",
        0,
        windows,
    );
    assert!(
        within(waiting.combined.unwrap_or_default(), 50.0),
        "an agent waiting on a tool keeps its 3 000 tokens over 60 s as 50 t/s while it \
         is inside the row window: {:?}",
        waiting.combined
    );
    let idle = snapshot_with_windows(
        &[waiter(TimeDelta::minutes(9))],
        &[],
        "2026-12-02T12:00:00Z",
        0,
        windows,
    );
    assert_eq!(idle.rows[0].tokens_per_second, None);
    assert_eq!(
        idle.combined, None,
        "nine minutes without an answer is past the row window, the row shows no speed \
         and Combined must not show one either: {:?}",
        idle.combined
    );
}
