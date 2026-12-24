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
fn an_island_window_change_drops_the_number_measured_over_the_old_one() {
    let switches = speed_switches();
    let measured = live_running_snapshot(Some(240.0));
    let gap = live_running_snapshot(None);
    assert_eq!(switches.collapsed(&measured).speed, "240 t/s");
    switches
        .speed
        .choices()
        .set(&ISLAND_SPEED_WINDOW, SpeedWindow::S15);
    assert_eq!(
        switches.collapsed(&gap).speed,
        "",
        "the number measured over the old island window survived the change"
    );
}

fn silent(snapshot: &IslandSnapshot) -> IslandSnapshot {
    let mut silent = snapshot.clone();
    silent.live_tokens_per_second = None;
    silent.combined = None;
    for row in &mut silent.rows {
        row.tokens_per_second = None;
        for agent in &mut row.children {
            agent.tokens_per_second = None;
        }
    }
    silent
}

fn working_at(name: &str, speed: f64) -> SessionRow {
    SessionRow {
        tokens_per_second: Some(speed),
        ..running_row(name)
    }
}

fn row_speeds(switches: &DisplaySwitches, snapshot: &IslandSnapshot) -> Vec<(String, bool)> {
    let view = switches.expanded(snapshot, utc("2026-11-25T06:20:00Z"));
    view.rows
        .iter()
        .map(|row| (row.speed.to_string(), row.speed_held))
        .collect()
}

fn fresh(speed: &str) -> (String, bool) {
    (speed.to_string(), false)
}

fn held(speed: &str) -> (String, bool) {
    (speed.to_string(), true)
}

#[test]
fn a_working_row_without_a_fresh_answer_holds_its_last_speed_until_the_next_one() {
    let switches = speed_switches();
    let measured = snapshot_with_rows(vec![working_at("one", 120.0), working_at("two", 50.0)]);
    assert_eq!(
        row_speeds(&switches, &measured),
        [fresh("120 t/s"), fresh("50 t/s")]
    );
    let mut gap = silent(&measured);
    gap.rows.reverse();
    assert_eq!(
        row_speeds(&switches, &gap),
        [held("50 t/s"), held("120 t/s")]
    );
    gap.rows[1].tokens_per_second = Some(80.0);
    assert_eq!(
        row_speeds(&switches, &gap),
        [held("50 t/s"), fresh("80 t/s")]
    );
}

#[test]
fn an_agent_that_went_silent_under_a_closed_row_shows_its_held_speed_once_the_row_opens() {
    let switches = speed_switches();
    let mut thread = working_at("thread", 120.0);
    thread.children = vec![working_at("agent", 50.0)];
    let measured = snapshot_with_rows(vec![thread]);
    assert_eq!(row_speeds(&switches, &measured), [fresh("120 t/s")]);
    switches.flip_fold("thread");
    assert_eq!(
        row_speeds(&switches, &silent(&measured)),
        [held("120 t/s"), held("50 t/s")]
    );
}

#[test]
fn a_row_that_stops_working_drops_its_held_speed() {
    let switches = speed_switches();
    let measured = snapshot_with_rows(vec![working_at("fast", 120.0)]);
    let gap = silent(&measured);
    let mut stopped = gap.clone();
    stopped.rows[0].running_since = None;
    let shown = [&measured, &gap, &stopped, &gap].map(|now| row_speeds(&switches, now).remove(0));
    assert_eq!(
        shown,
        [fresh("120 t/s"), held("120 t/s"), fresh(""), fresh("")]
    );
}

#[test]
fn a_new_row_window_or_an_off_switch_drops_the_held_row_speeds() {
    let measured = snapshot_with_rows(vec![working_at("fast", 120.0)]);
    let gap = silent(&measured);
    let new_window = |switches: &DisplaySwitches| {
        let choices = switches.speed.choices();
        choices.set(&ROW_SPEED_WINDOW, SpeedWindow::S30);
    };
    let off_and_on = |switches: &DisplaySwitches| {
        switches.speed.set_shown(false);
        assert_eq!(row_speeds(switches, &measured), [fresh("")]);
        switches.speed.set_shown(true);
    };
    let changes: [&dyn Fn(&DisplaySwitches); 2] = [&new_window, &off_and_on];
    for change in changes {
        let switches = speed_switches();
        row_speeds(&switches, &measured);
        assert_eq!(row_speeds(&switches, &gap), [held("120 t/s")]);
        change(&switches);
        assert_eq!(row_speeds(&switches, &gap), [fresh("")]);
    }
}

fn brightest_speed_pixel(island: &IslandWindow, view: &ExpandedView) -> u8 {
    show_expanded(island, view);
    let buffer = magic_island_ui_kit::test_platform::render_last_window_to_buffer(640, 200);
    let right = (island.get_island_x() + island.get_island_width() - 14.0) as usize;
    (57..77)
        .flat_map(|y| &buffer[y * 640 + right - 48..y * 640 + right])
        .map(|pixel| pixel.r)
        .max()
        .expect("the speed column has pixels")
}

#[test]
fn a_held_speed_is_drawn_dimmer_than_a_fresh_one() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    island.set_expansion(1.0);
    let switches = speed_switches();
    let measured = snapshot_with_rows(vec![working_at("fast", 120.0)]);
    let now = utc("2026-11-25T06:20:00Z");
    let bright = brightest_speed_pixel(&island, &switches.expanded(&measured, now));
    let dim = brightest_speed_pixel(&island, &switches.expanded(&silent(&measured), now));
    assert!(
        (0x30..0x48).contains(&dim) && bright > 0x80,
        "held {dim:#x}, fresh {bright:#x}"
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
    assert_eq!(switches.collapsed(&gap).speed, "240 t/s");
    switches.speed.set_shown(false);
    assert_eq!(switches.collapsed(&gap).speed, "");
    assert_eq!(switches.expanded(&measured, now).rows[0].speed, "");
    switches.speed.set_shown(true);
    assert_eq!(
        switches.collapsed(&gap).speed,
        "",
        "the switch held a number for the island while it was off"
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
