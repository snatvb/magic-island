use super::*;
use crate::speed_tick::speed_rebuild_interval;
use magic_island_settings::Choice;
use magic_island_settings::{ISLAND_SPEED_MODE, ISLAND_SPEED_WINDOW, IslandSpeedMode, SpeedWindow};
use std::sync::atomic::Ordering;

fn snapshot_at_the_wake(
    time: &ManualTime,
    snapshots: &Receiver<IslandSnapshot>,
    wake: Duration,
    why: &str,
) -> IslandSnapshot {
    let just_before = wake - Duration::from_millis(1);
    time.run_for(just_before);
    expect_no_snapshot(snapshots, time);
    time.run_for(Duration::from_millis(2));
    snapshots
        .try_recv()
        .unwrap_or_else(|_| panic!("no snapshot right after the {wake:?} wake: {why}"))
}

fn expect_quiet_for(time: &ManualTime, snapshots: &Receiver<IslandSnapshot>, span: Duration) {
    time.run_in_steps(span, Duration::from_millis(500));
    expect_no_snapshot(snapshots, time);
}

#[test]
fn a_running_session_takes_the_island_speed_out_within_five_seconds_of_its_minute() {
    let root = TempRoot::new("loop-speed-fade");
    let content = format!(
        "{}\n{}",
        prompt("2026-12-04T12:00:00.000Z"),
        assistant(
            "2026-12-04T12:00:20.000Z",
            "msg_live",
            "claude-opus-5-5",
            "tool_use",
            10,
            1_200,
        )
    );
    root.write("p/live.jsonl", &content, None);
    let (seconds, clock) = movable_clock(utc("2026-12-04T12:00:25Z"));
    let speed = SpeedWindowSwitches::default();
    speed.set_shown(true);
    let mut source = root.source(clock).with_speed_switches(speed);
    source.cold_scan().expect("the cold scan");
    let (events, snapshots, handle, time) = spawn_loop(source, loop_timings(20, 10_000));

    let first = next_snapshot(&snapshots, Duration::from_secs(2));
    assert_eq!(first.live_tokens_per_second, Some(20.0));

    seconds.store(utc("2026-12-04T12:01:21Z").timestamp(), Ordering::SeqCst);
    let faded = snapshot_at_the_wake(
        &time,
        &snapshots,
        Duration::from_secs(5),
        "while a live speed is published the loop must wake at least every five seconds",
    );
    assert_eq!(faded.live_tokens_per_second, None);
    expect_quiet_for(&time, &snapshots, Duration::from_secs(6));
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn a_row_speed_goes_out_after_its_window_although_the_island_speed_went_out_earlier() {
    let root = TempRoot::new("loop-row-speed-fade");
    let content = format!(
        "{}\n{}",
        prompt("2026-12-04T12:00:00.000Z"),
        assistant(
            "2026-12-04T12:00:20.000Z",
            "msg_live",
            "claude-opus-5-5",
            "tool_use",
            10,
            1_200,
        )
    );
    root.write("p/live.jsonl", &content, None);
    let (seconds, clock) = movable_clock(utc("2026-12-04T12:00:40Z"));
    let speed = SpeedWindowSwitches::new(SpeedWindow::S5, SpeedWindow::M1);
    speed.set_shown(true);
    let mut source = root.source(clock).with_speed_switches(speed);
    source.cold_scan().expect("the cold scan");
    let (events, snapshots, handle, time) = spawn_loop(source, loop_timings(20, 10_000));

    let first = next_snapshot(&snapshots, Duration::from_secs(2));
    assert_eq!(first.live_tokens_per_second, None);
    assert_eq!(first.rows[0].tokens_per_second, Some(60.0));

    seconds.store(utc("2026-12-04T12:01:21Z").timestamp(), Ordering::SeqCst);
    let faded = snapshot_at_the_wake(
        &time,
        &snapshots,
        Duration::from_secs(5),
        "while a row shows a speed the loop must wake at least every five seconds",
    );
    assert_eq!(faded.rows[0].tokens_per_second, None);
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn a_fifteen_second_island_window_takes_the_speed_out_within_twenty_seconds_of_the_output() {
    let root = TempRoot::new("loop-speed-15s");
    let content = format!(
        "{}\n{}",
        prompt("2026-12-04T12:00:00.000Z"),
        assistant(
            "2026-12-04T12:00:20.000Z",
            "msg_live",
            "claude-opus-5-5",
            "tool_use",
            10,
            1_200,
        )
    );
    root.write("p/live.jsonl", &content, None);
    let (seconds, clock) = movable_clock(utc("2026-12-04T12:00:25Z"));
    let speed = SpeedWindowSwitches::new(SpeedWindow::S15, SpeedWindow::M5);
    speed.set_shown(true);
    let mut source = root.source(clock).with_speed_switches(speed);
    source.cold_scan().expect("the cold scan");
    let (events, snapshots, handle, time) = spawn_loop(source, loop_timings(20, 10_000));

    let first = next_snapshot(&snapshots, Duration::from_secs(2));
    assert_eq!(
        first.live_tokens_per_second,
        Some(40.0),
        "a 15 s window holds 10 of the answer's 20 s: 600 of its 1 200 tokens over 15 s"
    );

    seconds.store(utc("2026-12-04T12:00:40Z").timestamp(), Ordering::SeqCst);
    let faded = snapshot_at_the_wake(
        &time,
        &snapshots,
        Duration::from_secs(5),
        "while a live speed is published the loop must wake at least every five seconds",
    );
    assert_eq!(
        faded.live_tokens_per_second, None,
        "20 s after the last answer a 15 s window has nothing left to show"
    );
    expect_quiet_for(&time, &snapshots, Duration::from_secs(6));
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn a_five_second_island_window_takes_the_speed_out_within_eight_seconds_of_the_output() {
    let root = TempRoot::new("loop-speed-5s");
    let content = format!(
        "{}\n{}",
        prompt("2026-12-04T12:00:00.000Z"),
        assistant(
            "2026-12-04T12:00:20.000Z",
            "msg_live",
            "claude-opus-5-5",
            "tool_use",
            10,
            1_200,
        )
    );
    root.write("p/live.jsonl", &content, None);
    let (seconds, clock) = movable_clock(utc("2026-12-04T12:00:22Z"));
    let speed = SpeedWindowSwitches::new(SpeedWindow::S5, SpeedWindow::M5);
    speed.set_shown(true);
    let mut source = root.source(clock).with_speed_switches(speed);
    source.cold_scan().expect("the cold scan");
    let (events, snapshots, handle, time) = spawn_loop(source, loop_timings(20, 10_000));

    let first = next_snapshot(&snapshots, Duration::from_secs(2));
    assert_eq!(
        first.live_tokens_per_second,
        Some(36.0),
        "a 5 s window holds 3 of the answer's 20 s: 180 of its 1 200 tokens over 5 s"
    );

    seconds.store(utc("2026-12-04T12:00:26Z").timestamp(), Ordering::SeqCst);
    let faded = snapshot_at_the_wake(
        &time,
        &snapshots,
        Duration::from_millis(2_500),
        "while a live speed is published the loop must wake at least every half window",
    );
    assert_eq!(
        faded.live_tokens_per_second, None,
        "6 s after the last answer a 5 s window has nothing left to show"
    );
    expect_quiet_for(&time, &snapshots, Duration::from_secs(6));
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn a_fifteen_second_island_window_wakes_the_loop_and_combined_keeps_the_run_speed() {
    let root = TempRoot::new("loop-combined-15s");
    let content = format!(
        "{}\n{}",
        prompt("2026-12-04T12:00:00.000Z"),
        assistant(
            "2026-12-04T12:00:20.000Z",
            "msg_live",
            "claude-opus-5-5",
            "tool_use",
            10,
            1_200,
        )
    );
    root.write("p/live.jsonl", &content, None);
    let (seconds, clock) = movable_clock(utc("2026-12-04T12:00:26Z"));
    let speed = SpeedWindowSwitches::new(SpeedWindow::S15, SpeedWindow::M5);
    speed.set_shown(true);
    speed
        .choices()
        .set(&ISLAND_SPEED_MODE, IslandSpeedMode::Combined);
    let mut source = root.source(clock).with_speed_switches(speed);
    source.cold_scan().expect("the cold scan");
    let (events, snapshots, handle, time) = spawn_loop(source, loop_timings(20, 10_000));

    let first = next_snapshot(&snapshots, Duration::from_secs(2));
    assert_eq!(
        first.combined,
        Some(60.0),
        "the island window must keep the combined speed while the answer is inside it"
    );
    assert_eq!(first.rows[0].tokens_per_second, Some(60.0));

    seconds.store(utc("2026-12-04T12:00:36Z").timestamp(), Ordering::SeqCst);
    let faded = snapshot_at_the_wake(
        &time,
        &snapshots,
        Duration::from_secs(5),
        "while a speed is published the loop must wake at the island-window pace",
    );
    assert_eq!(
        faded.combined,
        Some(60.0),
        "16 s after the answer the agent still runs, so Combined keeps its speed since it started"
    );
    assert_eq!(
        faded.rows[0].tokens_per_second,
        Some(60.0),
        "the row window must keep the row speed after the island window has faded"
    );
    expect_quiet_for(&time, &snapshots, Duration::from_secs(6));
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn a_five_second_island_window_takes_the_throughput_out_and_combined_keeps_the_run_speed() {
    let root = TempRoot::new("loop-combined-5s");
    let content = format!(
        "{}\n{}",
        prompt("2026-12-04T12:00:00.000Z"),
        assistant(
            "2026-12-04T12:00:20.000Z",
            "msg_live",
            "claude-opus-5-5",
            "tool_use",
            10,
            1_200,
        )
    );
    root.write("p/live.jsonl", &content, None);
    let (seconds, clock) = movable_clock(utc("2026-12-04T12:00:22Z"));
    let speed = SpeedWindowSwitches::new(SpeedWindow::S5, SpeedWindow::M5);
    speed.set_shown(true);
    speed
        .choices()
        .set(&ISLAND_SPEED_MODE, IslandSpeedMode::Combined);
    let mut source = root.source(clock).with_speed_switches(speed);
    source.cold_scan().expect("the cold scan");
    let (events, snapshots, handle, time) = spawn_loop(source, loop_timings(20, 10_000));

    let first = next_snapshot(&snapshots, Duration::from_secs(2));
    assert_eq!(first.combined, Some(60.0));
    assert_eq!(first.live_tokens_per_second, Some(36.0));

    seconds.store(utc("2026-12-04T12:00:26Z").timestamp(), Ordering::SeqCst);
    let faded = snapshot_at_the_wake(
        &time,
        &snapshots,
        Duration::from_millis(2_500),
        "the loop must wake at half the island window",
    );
    assert_eq!(
        faded.combined,
        Some(60.0),
        "6 s after the answer the agent still runs, so Combined keeps its speed since it started"
    );
    assert_eq!(
        faded.live_tokens_per_second, None,
        "the throughput fades with the island window"
    );
    assert_eq!(
        faded.rows[0].tokens_per_second,
        Some(60.0),
        "only the row window may keep a row speed, and it does"
    );
    expect_quiet_for(&time, &snapshots, Duration::from_secs(6));
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn a_speed_window_change_wakes_the_loop_before_the_idle_rebuild() {
    let root = TempRoot::new("loop-speed-wake");
    let content = format!(
        "{}\n{}",
        prompt("2026-12-04T12:00:00.000Z"),
        assistant(
            "2026-12-04T12:00:20.000Z",
            "msg_live",
            "claude-opus-5-5",
            "tool_use",
            10,
            1_200,
        )
    );
    root.write("p/live.jsonl", &content, None);
    let (_, clock) = movable_clock(utc("2026-12-04T12:00:40Z"));
    let speed = SpeedWindowSwitches::new(SpeedWindow::S5, SpeedWindow::M5);
    speed.set_shown(true);
    let mut source = root.source(clock).with_speed_switches(speed.clone());
    source.cold_scan().expect("the cold scan");
    let (events, snapshots, handle, time) = spawn_loop(source, loop_timings(20, 10_000));

    let first = next_snapshot(&snapshots, Duration::from_secs(2));
    assert_eq!(first.live_tokens_per_second, None);

    speed.choices().set(&ISLAND_SPEED_WINDOW, SpeedWindow::M1);
    events.send(DataEvent::ViewChanged).unwrap();
    time.run_for(Duration::from_millis(20));
    let lit = snapshots.try_recv().expect(
        "the panel change must reach the island once its batch ends: a settings change \
         must wake the loop instead of waiting for the idle rebuild",
    );
    assert_eq!(
        lit.live_tokens_per_second,
        Some(20.0),
        "a 60 s window over the answer 20 s old must read 1 200 tokens as 20 t/s"
    );
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn a_speed_switch_off_gives_the_loop_no_speed_wakeups() {
    let root = TempRoot::new("loop-speed-off");
    let content = format!(
        "{}\n{}",
        prompt("2026-12-04T12:00:00.000Z"),
        assistant(
            "2026-12-04T12:00:20.000Z",
            "msg_live",
            "claude-opus-5-5",
            "tool_use",
            10,
            1_200,
        )
    );
    root.write("p/live.jsonl", &content, None);
    let (seconds, clock) = movable_clock(utc("2026-12-04T12:00:22Z"));
    let mut source = root
        .source(clock)
        .with_speed_switches(SpeedWindowSwitches::new(SpeedWindow::S5, SpeedWindow::M5));
    source.cold_scan().expect("the cold scan");
    let (events, snapshots, handle, time) = spawn_loop(source, loop_timings(20, 10_000));

    let first = next_snapshot(&snapshots, Duration::from_secs(2));
    assert_eq!(first.live_tokens_per_second, Some(36.0));

    seconds.store(utc("2026-12-04T12:00:26Z").timestamp(), Ordering::SeqCst);
    expect_quiet_for(&time, &snapshots, Duration::from_secs(6));
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn a_five_second_window_rebuilds_the_live_speed_every_two_and_a_half_seconds() {
    assert_eq!(
        speed_rebuild_interval(SpeedWindow::S5),
        Duration::from_millis(2_500)
    );
}

#[test]
fn every_window_from_fifteen_seconds_keeps_the_live_speed_rebuild_every_five_seconds() {
    for window in [
        SpeedWindow::S15,
        SpeedWindow::S30,
        SpeedWindow::M1,
        SpeedWindow::M2,
        SpeedWindow::M5,
    ] {
        assert_eq!(
            speed_rebuild_interval(window),
            Duration::from_secs(5),
            "{}",
            window.word()
        );
    }
}
