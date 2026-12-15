use super::*;
use magic_island_settings::{
    ISLAND_SPEED_MODE, ISLAND_SPEED_WINDOW, ROW_SPEED_WINDOW, SpeedWindow,
};

pub(super) fn live_snapshot_with_row(speed: f64) -> IslandSnapshot {
    let mut snapshot = snapshot(
        running(vec![Provider::Claude], 1.0, 1),
        LimitRings::default(),
    );
    snapshot.live_tokens_per_second = Some(speed);
    let mut row = session_row(
        "magic-island",
        "qwen3.8-flash-next",
        1.0,
        Some(utc("2026-11-25T06:19:00Z")),
        Some(utc("2026-11-25T06:19:30Z")),
    );
    row.tokens_per_second = Some(speed);
    snapshot.rows = vec![row];
    snapshot
}

fn live_snapshot_with_two_numbers(throughput: f64, row_speed: f64) -> IslandSnapshot {
    let mut snapshot = live_snapshot_with_row(throughput);
    snapshot.rows[0].tokens_per_second = Some(row_speed);
    snapshot.combined = Some(row_speed);
    snapshot
}

fn live_running_snapshot(speed: Option<f64>) -> IslandSnapshot {
    let mut live = snapshot(
        running(vec![Provider::Claude], 1.0, 1),
        LimitRings::default(),
    );
    live.live_tokens_per_second = speed;
    live
}

fn speed_switches() -> DisplaySwitches {
    switches(
        ShareRings::Off,
        SharePeriod::Week,
        LimitRingMode::Off,
        OuterRing::FiveHour,
        true,
    )
}

#[test]
fn the_collapsed_island_shows_the_chosen_speed_number() {
    let snapshot = live_snapshot_with_two_numbers(240.0, 98.4);
    let throughput = collapsed_view(
        &snapshot,
        LimitRingMode::Off,
        OuterRing::FiveHour,
        true,
        IslandSpeedMode::Throughput,
        TimeMark::On,
    );
    assert_eq!(throughput.speed, "240 t/s");
    let combined = collapsed_view(
        &snapshot,
        LimitRingMode::Off,
        OuterRing::FiveHour,
        true,
        IslandSpeedMode::Combined,
        TimeMark::On,
    );
    assert_eq!(combined.speed, "98 t/s");
    let mut without_sum = snapshot.clone();
    without_sum.combined = None;
    let no_sum = collapsed_view(
        &without_sum,
        LimitRingMode::Off,
        OuterRing::FiveHour,
        true,
        IslandSpeedMode::Combined,
        TimeMark::On,
    );
    assert_eq!(
        no_sum.speed, "",
        "Combined must not fall back to the throughput number"
    );
}

#[test]
fn the_island_speed_switch_answers_for_the_collapsed_number() {
    let snapshot = live_snapshot_with_two_numbers(240.0, 98.4);
    let now = utc("2026-11-25T06:20:00Z");
    let switches = switches(
        ShareRings::Off,
        SharePeriod::Week,
        LimitRingMode::Off,
        OuterRing::FiveHour,
        true,
    );
    let (collapsed, _) = switches.views(&snapshot, now);
    assert_eq!(collapsed.speed, "240 t/s");
    switches
        .speed
        .choices()
        .set(&ISLAND_SPEED_MODE, IslandSpeedMode::Combined);
    let (collapsed, _) = switches.views(&snapshot, now);
    assert_eq!(
        collapsed.speed, "98 t/s",
        "the island must show the sum the rows add to"
    );
}

#[test]
fn the_island_speed_switch_starts_where_the_settings_file_said() {
    let settings = Settings {
        show_speed: true,
        island_speed_mode: IslandSpeedMode::Combined,
        ..Settings::default()
    };
    let switches = DisplaySwitches::new(SpeedWindowSwitches::from_settings(&settings));
    assert_eq!(
        switches.speed.choices().get(&ISLAND_SPEED_MODE),
        IslandSpeedMode::Combined
    );
    let snapshot = live_snapshot_with_two_numbers(240.0, 98.4);
    let collapsed = switches.collapsed(&snapshot);
    assert_eq!(collapsed.speed, "98 t/s");
}

#[test]
fn the_collapsed_speed_holds_its_last_number_while_the_run_goes_on() {
    let switches = speed_switches();
    let snapshot = live_running_snapshot(Some(240.0));
    assert_eq!(switches.collapsed(&snapshot).speed, "240 t/s");
    let gap = live_running_snapshot(None);
    assert_eq!(
        switches.collapsed(&gap).speed,
        "240 t/s",
        "the speed vanished although the island kept running"
    );
}

#[test]
fn the_end_of_a_run_drops_the_held_speed_and_the_next_run_starts_blank() {
    let switches = speed_switches();
    let measured = live_running_snapshot(Some(240.0));
    assert_eq!(switches.collapsed(&measured).speed, "240 t/s");
    let gap = live_running_snapshot(None);
    assert_eq!(switches.collapsed(&gap).speed, "240 t/s");
    let stopped = snapshot(Collapsed::Idle { usd: Some(1.0) }, LimitRings::default());
    assert_eq!(switches.collapsed(&stopped).speed, "");
    assert_eq!(
        switches.collapsed(&gap).speed,
        "",
        "the new run showed the number the old run left behind"
    );
}

#[test]
fn a_speed_mode_change_drops_the_number_measured_the_other_way() {
    let switches = speed_switches();
    let snapshot = live_snapshot_with_two_numbers(240.0, 98.4);
    assert_eq!(switches.collapsed(&snapshot).speed, "240 t/s");
    let mut gap = snapshot.clone();
    gap.live_tokens_per_second = None;
    gap.combined = None;
    assert_eq!(
        switches.collapsed(&gap).speed,
        "240 t/s",
        "the island blinked its speed out mid-run"
    );
    switches
        .speed
        .choices()
        .set(&ISLAND_SPEED_MODE, IslandSpeedMode::Combined);
    assert_eq!(
        switches.collapsed(&gap).speed,
        "",
        "the new mode showed the number measured the old way"
    );
}

#[test]
fn a_speed_window_change_drops_the_held_number() {
    let switches = speed_switches();
    let mut snapshot = live_running_snapshot(Some(240.0));
    assert_eq!(switches.collapsed(&snapshot).speed, "240 t/s");
    snapshot.live_tokens_per_second = None;
    assert_eq!(switches.collapsed(&snapshot).speed, "240 t/s");
    switches
        .speed
        .choices()
        .set(&ISLAND_SPEED_WINDOW, SpeedWindow::S15);
    assert_eq!(
        switches.collapsed(&snapshot).speed,
        "",
        "the number measured over the old window survived the change"
    );
}

#[test]
fn the_island_and_the_rows_hold_their_numbers_separately() {
    let switches = speed_switches();
    let now = utc("2026-11-25T06:20:00Z");
    let measured = live_snapshot_with_two_numbers(240.0, 98.4);
    let mut gap = measured.clone();
    gap.live_tokens_per_second = None;
    gap.rows[0].tokens_per_second = None;
    assert_eq!(switches.collapsed(&measured).speed, "240 t/s");
    assert_eq!(switches.expanded(&measured, now).rows[0].speed, "98 t/s");
    assert_eq!(switches.collapsed(&gap).speed, "240 t/s");
    assert_eq!(switches.expanded(&gap, now).rows[0].speed, "98 t/s");
    switches
        .speed
        .choices()
        .set(&ISLAND_SPEED_WINDOW, SpeedWindow::S15);
    assert_eq!(
        switches.collapsed(&gap).speed,
        "",
        "the number measured over the old island window survived the change"
    );
    assert_eq!(
        switches.expanded(&gap, now).rows[0].speed,
        "98 t/s",
        "the row lost its held speed when only the island's window changed"
    );
    assert_eq!(switches.collapsed(&measured).speed, "240 t/s");
    switches
        .speed
        .choices()
        .set(&ROW_SPEED_WINDOW, SpeedWindow::S30);
    assert_eq!(
        switches.expanded(&gap, now).rows[0].speed,
        "",
        "the speed measured over the old row window survived the change"
    );
    assert_eq!(
        switches.collapsed(&gap).speed,
        "240 t/s",
        "the island lost its held number when only the row window changed"
    );
}

#[test]
fn a_row_window_change_drops_the_speeds_measured_over_the_old_window() {
    let switches = speed_switches();
    let now = utc("2026-11-25T06:20:00Z");
    let mut fast = running_row("fast");
    fast.tokens_per_second = Some(120.0);
    let measured = snapshot_with_rows(vec![fast]);
    assert_eq!(switches.expanded(&measured, now).rows[0].speed, "120 t/s");
    let mut gap = measured.clone();
    gap.rows[0].tokens_per_second = None;
    assert_eq!(
        switches.expanded(&gap, now).rows[0].speed,
        "120 t/s",
        "the running row blinked its speed out"
    );
    switches
        .speed
        .choices()
        .set(&ROW_SPEED_WINDOW, SpeedWindow::S30);
    assert_eq!(
        switches.expanded(&gap, now).rows[0].speed,
        "",
        "the speed measured over the old row window survived the change"
    );
}

#[test]
fn a_row_that_becomes_someones_sub_row_keeps_its_held_speed() {
    let switches = speed_switches();
    let now = utc("2026-11-25T06:20:00Z");
    let mut worker = running_row("worker");
    worker.tokens_per_second = Some(120.0);
    let own = snapshot_with_rows(vec![worker.clone()]);
    assert_eq!(switches.expanded(&own, now).rows[0].speed, "120 t/s");
    worker.tokens_per_second = None;
    let mut thread = running_row("thread");
    thread.children = vec![worker];
    let under = snapshot_with_rows(vec![thread]);
    let held = switches.expanded(&under, now);
    assert_eq!(held.rows.len(), 2, "the sub row did not appear");
    assert_eq!(held.rows[0].speed, "");
    assert_eq!(
        held.rows[1].speed, "120 t/s",
        "the row lost its held speed when the T3 link moved it under the thread"
    );
}

#[test]
fn running_rows_hold_their_own_speeds_across_a_swap() {
    let switches = speed_switches();
    let now = utc("2026-11-25T06:20:00Z");
    let mut one = running_row("one");
    one.tokens_per_second = Some(120.0);
    let mut two = running_row("two");
    two.tokens_per_second = Some(50.0);
    let measured = snapshot_with_rows(vec![one, two]);
    let shown = switches.expanded(&measured, now);
    assert_eq!(shown.rows[0].speed, "120 t/s");
    assert_eq!(shown.rows[1].speed, "50 t/s");
    let mut quiet = measured.clone();
    for row in &mut quiet.rows {
        row.tokens_per_second = None;
    }
    let held = switches.expanded(&quiet, now);
    assert_eq!(
        held.rows[0].speed, "120 t/s",
        "the first row lost the speed it had measured"
    );
    assert_eq!(
        held.rows[1].speed, "50 t/s",
        "the second row lost the speed it had measured"
    );
    let mut swapped = quiet.clone();
    swapped.rows.reverse();
    let held = switches.expanded(&swapped, now);
    assert_eq!(
        held.rows[0].speed, "50 t/s",
        "the swapped rows exchanged their speeds"
    );
    assert_eq!(
        held.rows[1].speed, "120 t/s",
        "the swapped rows exchanged their speeds"
    );
}

#[test]
fn a_row_that_stops_running_drops_its_held_speed() {
    let switches = speed_switches();
    let now = utc("2026-11-25T06:20:00Z");
    let mut fast = running_row("fast");
    fast.tokens_per_second = Some(120.0);
    let measured = snapshot_with_rows(vec![fast]);
    assert_eq!(switches.expanded(&measured, now).rows[0].speed, "120 t/s");
    let mut gap = measured.clone();
    gap.rows[0].tokens_per_second = None;
    assert_eq!(
        switches.expanded(&gap, now).rows[0].speed,
        "120 t/s",
        "the running row blinked its speed out"
    );
    let mut stopped = gap.clone();
    stopped.rows[0].running_since = None;
    assert_eq!(switches.expanded(&stopped, now).rows[0].speed, "");
    assert_eq!(
        switches.expanded(&gap, now).rows[0].speed,
        "",
        "the row showed the speed it had before it stopped"
    );
}

#[test]
fn the_off_speed_switch_shows_and_holds_nothing() {
    let switches = speed_switches();
    let now = utc("2026-11-25T06:20:00Z");
    let measured = live_snapshot_with_two_numbers(240.0, 98.4);
    assert_eq!(switches.collapsed(&measured).speed, "240 t/s");
    assert_eq!(switches.expanded(&measured, now).rows[0].speed, "98 t/s");
    let mut gap = measured.clone();
    gap.live_tokens_per_second = None;
    gap.rows[0].tokens_per_second = None;
    assert_eq!(switches.collapsed(&gap).speed, "240 t/s");
    assert_eq!(switches.expanded(&gap, now).rows[0].speed, "98 t/s");
    switches.speed.set_shown(false);
    assert_eq!(switches.collapsed(&gap).speed, "");
    assert_eq!(switches.expanded(&gap, now).rows[0].speed, "");
    switches.speed.set_shown(true);
    assert_eq!(
        switches.collapsed(&gap).speed,
        "",
        "the switch held a number for the island while it was off"
    );
    assert_eq!(
        switches.expanded(&gap, now).rows[0].speed,
        "",
        "the switch held a number for the row while it was off"
    );
}

#[test]
fn the_panel_rows_hide_the_speed_when_the_switch_is_off() {
    let snapshot = live_snapshot_with_row(98.4);
    let now = utc("2026-11-25T06:20:00Z");
    let on = expanded_view(&snapshot, now, ShareRings::Money, SharePeriod::Week, true);
    assert_eq!(on.rows[0].speed.to_string(), "98 t/s");
    let off = expanded_view(&snapshot, now, ShareRings::Money, SharePeriod::Week, false);
    assert_eq!(off.rows[0].speed.to_string(), "");
    assert_eq!(off.rows[0].cost, on.rows[0].cost);
}
