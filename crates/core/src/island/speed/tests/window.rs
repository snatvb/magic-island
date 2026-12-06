use crate::claude::SessionLog;
use crate::claude::record::ClaudeRecord;
use crate::island::fixtures::{
    answer_at, push, running_with_output, snapshot, snapshot_with_windows, utc, within,
};
use crate::island::*;
use crate::settings::SpeedWindow;

#[test]
fn the_island_speed_divides_the_output_inside_its_window_by_its_window() {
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
        now - TimeDelta::seconds(80),
        now - TimeDelta::seconds(20),
        600,
    );
    let snapshot = snapshot(&[first, second], &[], "2026-12-02T12:00:00Z", 0);
    assert!(
        within(
            snapshot.live_tokens_per_second.unwrap_or_default(),
            1_000.0 / 60.0
        ),
        "of the 1 200-token answer only its last 30 s and of the 600-token one only its \
         last 40 s lie inside the minute: {:?}",
        snapshot.live_tokens_per_second
    );
}

#[test]
fn the_island_speed_is_out_while_nothing_runs_or_the_minute_counted_nothing() {
    let now = utc("2026-12-02T12:00:00Z");
    let closed = {
        let mut session = Session::new(Provider::Claude, "a".to_string());
        let mut session_log = SessionLog::default();
        push(
            &mut session,
            &mut session_log,
            [
                ClaudeRecord::Prompt {
                    at: now - TimeDelta::seconds(40),
                },
                answer_at(now - TimeDelta::seconds(20), "msg_1", true, 1_000),
            ],
        );
        session
    };
    assert_eq!(
        snapshot(&[closed], &[], "2026-12-02T12:00:00Z", 0).live_tokens_per_second,
        None,
        "a closed session must not light the island speed"
    );
    let stale = running_with_output(
        Provider::Claude,
        "b",
        now - TimeDelta::minutes(3),
        now - TimeDelta::minutes(2),
        5_000,
    );
    assert_eq!(
        snapshot(&[stale], &[], "2026-12-02T12:00:00Z", 0).live_tokens_per_second,
        None,
        "the running session's last answer ended over a minute ago"
    );
}

#[test]
fn the_island_window_decides_which_output_counts_and_what_it_is_divided_by() {
    let now = utc("2026-12-02T12:00:00Z");
    let sessions = || {
        [
            running_with_output(
                Provider::Claude,
                "older",
                now - TimeDelta::seconds(80),
                now - TimeDelta::seconds(20),
                300,
            ),
            running_with_output(
                Provider::OpenCode,
                "recent",
                now - TimeDelta::seconds(20),
                now - TimeDelta::seconds(5),
                150,
            ),
        ]
    };
    let minute = snapshot_with_windows(
        &sessions(),
        &[],
        "2026-12-02T12:00:00Z",
        0,
        SpeedWindows {
            island: SpeedWindow::M1,
            row: SpeedWindow::M5,
        },
    );
    assert!(
        within(
            minute.live_tokens_per_second.unwrap_or_default(),
            350.0 / 60.0
        ),
        "a 60 s window must keep the 40 s of the answer that ended 20 s ago which lie \
         inside it, the whole answer that ended 5 s ago, and divide by 60"
    );
    let quarter = snapshot_with_windows(
        &sessions(),
        &[],
        "2026-12-02T12:00:00Z",
        0,
        SpeedWindows {
            island: SpeedWindow::S15,
            row: SpeedWindow::M5,
        },
    );
    assert!(
        within(
            quarter.live_tokens_per_second.unwrap_or_default(),
            100.0 / 15.0
        ),
        "a 15 s window must keep only the last 10 s of the answer that ended 5 s ago \
         (the one that ended 20 s ago is gone) and divide by 15"
    );
}

#[test]
fn the_five_second_island_window_counts_an_answer_three_seconds_ago_and_not_one_seven_seconds_ago()
{
    let now = utc("2026-12-02T12:00:00Z");
    let sessions = [
        running_with_output(
            Provider::Claude,
            "fresh",
            now - TimeDelta::seconds(10),
            now - TimeDelta::seconds(3),
            350,
        ),
        running_with_output(
            Provider::OpenCode,
            "gone",
            now - TimeDelta::seconds(90),
            now - TimeDelta::seconds(7),
            150,
        ),
    ];
    let five = snapshot_with_windows(
        &sessions,
        &[],
        "2026-12-02T12:00:00Z",
        0,
        SpeedWindows {
            island: SpeedWindow::S5,
            row: SpeedWindow::M5,
        },
    );
    assert!(
        within(five.live_tokens_per_second.unwrap_or_default(), 20.0),
        "a 5 s window must count the 2 s of the 7 s answer that ended 3 s ago which lie \
         inside it, drop the answer that ended 7 s ago and divide by 5"
    );
}

#[test]
fn the_island_speed_spreads_an_answer_over_its_own_span() {
    let now = utc("2026-12-02T12:00:00Z");
    let writer = running_with_output(
        Provider::Claude,
        "long",
        now - TimeDelta::seconds(62),
        now - TimeDelta::seconds(2),
        9_000,
    );
    let five = snapshot_with_windows(
        &[writer],
        &[],
        "2026-12-02T12:00:00Z",
        0,
        SpeedWindows {
            island: SpeedWindow::S5,
            row: SpeedWindow::M5,
        },
    );
    assert!(
        within(five.live_tokens_per_second.unwrap_or_default(), 90.0),
        "9 000 tokens written over 60 s and ending 2 s ago must show the 3 s of its span \
         inside the 5 s window, not 9 000 divided by 5: {:?}",
        five.live_tokens_per_second
    );
}

#[test]
fn an_answer_covering_the_whole_window_shows_its_own_rate() {
    let now = utc("2026-12-02T12:00:00Z");
    let writer = running_with_output(
        Provider::Claude,
        "open",
        now - TimeDelta::seconds(60),
        now,
        9_000,
    );
    let five = snapshot_with_windows(
        &[writer],
        &[],
        "2026-12-02T12:00:00Z",
        0,
        SpeedWindows {
            island: SpeedWindow::S5,
            row: SpeedWindow::M5,
        },
    );
    assert!(
        within(five.live_tokens_per_second.unwrap_or_default(), 150.0),
        "9 000 tokens spread over 60 s read as their own 150 t/s, not 9 000 divided by 5: \
         {:?}",
        five.live_tokens_per_second
    );
}

#[test]
fn the_island_throughput_sums_parallel_writers_at_their_own_rates() {
    let now = utc("2026-12-02T12:00:00Z");
    let fast = running_with_output(
        Provider::Claude,
        "fast",
        now - TimeDelta::seconds(30),
        now,
        3_000,
    );
    let slower = running_with_output(
        Provider::OpenCode,
        "slow",
        now - TimeDelta::seconds(30),
        now,
        4_200,
    );
    let five = snapshot_with_windows(
        &[fast, slower],
        &[],
        "2026-12-02T12:00:00Z",
        0,
        SpeedWindows {
            island: SpeedWindow::S5,
            row: SpeedWindow::M5,
        },
    );
    assert!(
        within(five.live_tokens_per_second.unwrap_or_default(), 240.0),
        "a window inside both answers must read 100 + 140 = 240 t/s: {:?}",
        five.live_tokens_per_second
    );
}

#[test]
fn an_empty_island_window_falls_back_to_the_run_speed_and_a_wider_one_counts_the_answer() {
    let now = utc("2026-12-02T12:00:00Z");
    let answered = || {
        running_with_output(
            Provider::Claude,
            "slow",
            now - TimeDelta::seconds(239),
            now - TimeDelta::seconds(119),
            2_400,
        )
    };
    let faded = snapshot_with_windows(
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
        within(faded.rows[0].tokens_per_second.unwrap_or_default(), 20.0),
        "the 5 m row window must still show the answer that ended just under 2 minutes ago"
    );
    assert!(
        within(faded.combined.unwrap_or_default(), 20.0),
        "the 60 s island window holds no answer, so the running agent counts with its speed since it started: {:?}",
        faded.combined
    );
    let counted = snapshot_with_windows(
        &[answered()],
        &[],
        "2026-12-02T12:00:00Z",
        0,
        SpeedWindows {
            island: SpeedWindow::M2,
            row: SpeedWindow::M5,
        },
    );
    assert!(
        within(counted.combined.unwrap_or_default(), 20.0),
        "the 2 m island window must still count the answer overlapping its first second: {:?}",
        counted.combined
    );
}

#[test]
fn combined_is_out_when_no_row_has_a_speed_although_the_throughput_counted_the_tokens() {
    let now = utc("2026-12-02T12:00:00Z");
    let short_answers = running_with_output(
        Provider::Claude,
        "a",
        now - TimeDelta::seconds(40),
        now - TimeDelta::seconds(10),
        50,
    );
    let running = snapshot(&[short_answers], &[], "2026-12-02T12:00:00Z", 0);
    assert!(running.live_tokens_per_second.is_some());
    assert_eq!(running.combined, None);
    let closed = {
        let mut session = Session::new(Provider::Claude, "closed".to_string());
        let mut session_log = SessionLog::default();
        push(
            &mut session,
            &mut session_log,
            [
                ClaudeRecord::Prompt {
                    at: now - TimeDelta::seconds(40),
                },
                answer_at(now - TimeDelta::seconds(20), "msg_1", true, 1_000),
            ],
        );
        session
    };
    let closed_snapshot = snapshot(&[closed], &[], "2026-12-02T12:00:00Z", 0);
    assert_eq!(
        closed_snapshot.combined, None,
        "an idle row must not feed the combined sum"
    );
}

#[test]
fn the_throughput_and_combined_ignore_hidden_sessions() {
    let now = utc("2026-12-02T12:00:00Z");
    let visible = running_with_output(
        Provider::Claude,
        "visible",
        now - TimeDelta::seconds(20),
        now - TimeDelta::seconds(10),
        500,
    );
    let mut secret = running_with_output(
        Provider::Claude,
        "title",
        now - TimeDelta::seconds(20),
        now - TimeDelta::seconds(5),
        1_500,
    );
    secret.set_hidden();
    let snapshot = snapshot_with_windows(
        &[visible, secret],
        &[],
        "2026-12-02T12:00:00Z",
        0,
        SpeedWindows {
            island: SpeedWindow::M1,
            row: SpeedWindow::M5,
        },
    );
    assert!(
        within(
            snapshot.live_tokens_per_second.unwrap_or_default(),
            500.0 / 60.0
        ),
        "the hidden session's 1 500 tokens must stay out of the throughput: {:?}",
        snapshot.live_tokens_per_second
    );
    assert!(
        within(snapshot.combined.unwrap_or_default(), 50.0),
        "only the visible agent's 500 tokens in 10 s may feed the combined speed: {:?}",
        snapshot.combined
    );
}
