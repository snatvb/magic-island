mod empty_text;
mod icons;
mod limit_bars;
mod mark_edge;
mod row_flip;
mod share_flip;

use super::*;
use crate::presence_driver::{presence_frame, presence_target};
use crate::{OdometerGlyph, data::SpeedWindowSwitches};
use chrono::{DateTime, TimeDelta, Utc};
use magic_island_core::color::Rgb;
use magic_island_core::island::{Collapsed, LimitBar, LimitRing, LimitRings, SessionRow, Share};
use magic_island_core::limits::{LimitKind, PaceVerdict};
use magic_island_core::session::Provider;
use magic_island_core::settings::{
    DEFAULT_LIMIT_COLORS, ISLAND_SPEED_MODE, ISLAND_SPEED_WINDOW, IslandSpeedMode, LIMIT_RING,
    LimitColors, LimitRingMode, OUTER_RING, OuterRing, ROW_SPEED_WINDOW, RingStyle, SHARE_PERIOD,
    SHARE_RINGS, Settings, SharePeriod, ShareRings, SpeedWindow, TIME_MARK, TimeMark,
    limit_palette,
};
use magic_island_core::spring::SpringValue;
use std::collections::BTreeSet;
use std::f64::consts::PI;
use std::time::{Duration, Instant};

fn show_collapsed(island: &IslandWindow, view: &CollapsedView) {
    IslandOdometers::default().show_collapsed(island, view);
}

fn show_expanded(island: &IslandWindow, view: &ExpandedView) {
    IslandOdometers::default().show_expanded(island, view);
}

fn snapshot(collapsed: Collapsed, rings: LimitRings) -> IslandSnapshot {
    IslandSnapshot {
        collapsed,
        period: Period::default(),
        live_tokens_per_second: None,
        combined: None,
        rows: Vec::new(),
        limit_groups: Vec::new(),
        rings,
        today_usd: 0.0,
        week_usd: 0.0,
        month_usd: None,
        today_models: Vec::new(),
        today_agents: Vec::new(),
        week_models: Vec::new(),
        week_agents: Vec::new(),
        month_models: Vec::new(),
        month_agents: Vec::new(),
        unpriced_models: BTreeSet::new(),
        models_seen: BTreeSet::new(),
        reported_models: BTreeSet::new(),
    }
}

fn ring(used_percent: f64) -> LimitRing {
    LimitRing {
        kind: LimitKind::FiveHour,
        used_percent,
        time_left_percent: 100.0,
    }
}

fn week_ring(used_percent: f64) -> LimitRing {
    LimitRing {
        kind: LimitKind::SevenDay,
        used_percent,
        time_left_percent: 100.0,
    }
}

fn running(providers: Vec<Provider>, total_usd: f64, count: usize) -> Collapsed {
    Collapsed::Running {
        providers,
        total_usd,
        count,
    }
}

fn ring_at(used_percent: f64) -> (f64, RingTone) {
    let view = ring_view(used_percent);
    (view.left_percent, view.tone)
}

fn two_windows() -> LimitRings {
    LimitRings {
        five_hour: Some(ring(96.0)),
        week: Some(week_ring(30.0)),
        fuller: Some(ring(96.0)),
    }
}

#[test]
fn the_ring_shrinks_as_the_limit_is_used() {
    assert_eq!(ring_at(25.0), (75.0, RingTone::Calm));
    assert_eq!(ring_at(69.4), (100.0 - 69.4, RingTone::Calm));
}

#[test]
fn the_ring_warns_from_seventy_percent_used() {
    assert_eq!(ring_at(70.0), (30.0, RingTone::Warning));
    assert_eq!(ring_at(89.4), (100.0 - 89.4, RingTone::Warning));
}

#[test]
fn the_ring_turns_red_from_ninety_percent_used() {
    assert_eq!(ring_at(90.0), (10.0, RingTone::Danger));
    assert_eq!(ring_at(100.0), (0.0, RingTone::Danger));
}

#[test]
fn an_overrun_limit_leaves_an_empty_ring() {
    assert_eq!(ring_at(130.0), (0.0, RingTone::Danger));
}

#[test]
fn a_negative_reading_still_fills_the_ring_at_most_once() {
    assert_eq!(ring_at(-5.0), (100.0, RingTone::Calm));
}

#[test]
fn shown_left_never_shows_a_negative_or_minus_zero() {
    assert_eq!(shown_left(100.4), 0.0);
    assert!(shown_left(100.4).is_sign_positive());
    assert_eq!(shown_left(130.0), 0.0);
    assert!(shown_left(130.0).is_sign_positive());
}

#[test]
fn shown_left_shows_the_whole_percent_the_ring_is_drawn_at() {
    assert_eq!(shown_left(89.6), 10.0);
    assert_eq!(shown_left(89.4), 11.0);
    assert_eq!(shown_left(0.0), 100.0);
}

#[test]
fn the_ring_turns_red_where_the_bar_says_ten_percent_left() {
    assert_eq!(ring_view(89.6).tone, RingTone::Danger);
    assert_eq!(ring_view(89.4).tone, RingTone::Warning);
}

#[test]
fn the_ring_turns_amber_where_the_bar_says_thirty_percent_left() {
    assert_eq!(ring_view(69.6).tone, RingTone::Warning);
    assert_eq!(ring_view(69.4).tone, RingTone::Calm);
}

#[test]
fn the_ring_tones_map_to_the_slint_colour_slots() {
    assert_eq!(tone_index(RingTone::Calm), 0);
    assert_eq!(tone_index(RingTone::Warning), 1);
    assert_eq!(tone_index(RingTone::Danger), 2);
}

#[test]
fn the_speed_text_compacts_from_a_thousand_like_token_amounts() {
    let shown: Vec<String> = [999.0, 1_000.0, 1_200.0, 9_950.0]
        .into_iter()
        .map(speed_amount)
        .collect();
    assert_eq!(
        shown,
        ["999 t/s", "1.0k t/s", "1.2k t/s", "10k t/s"].map(String::from)
    );
}

#[test]
fn show_collapsed_puts_the_speed_text_on_the_island() {
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let mut live = snapshot(
        running(vec![Provider::Claude], 1.0, 1),
        LimitRings::default(),
    );
    live.live_tokens_per_second = Some(98.4);
    show_collapsed(
        &island,
        &collapsed_view(
            &live,
            LimitRingMode::Off,
            OuterRing::FiveHour,
            true,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        ),
    );
    crate::test_platform::render_last_window(640, 200);
    assert_eq!(island.get_speed().to_string(), "98 t/s");
    show_collapsed(
        &island,
        &collapsed_view(
            &snapshot(Collapsed::Idle { usd: Some(1.0) }, LimitRings::default()),
            LimitRingMode::Off,
            OuterRing::FiveHour,
            true,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        ),
    );
    assert_eq!(island.get_speed().to_string(), "");
}

fn live_snapshot_with_row(speed: f64) -> IslandSnapshot {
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

fn switches(
    rings: ShareRings,
    period: SharePeriod,
    mode: LimitRingMode,
    outer: OuterRing,
    show_speed: bool,
) -> DisplaySwitches {
    let settings = Settings {
        share_rings: rings,
        share_period: period,
        limit_ring: mode,
        outer_ring: outer,
        ..Settings::default()
    };
    let speed = SpeedWindowSwitches::from_settings(&settings);
    speed.set_shown(show_speed);
    DisplaySwitches::new(speed)
}

fn live_snapshot_with_two_numbers(throughput: f64, row_speed: f64) -> IslandSnapshot {
    let mut snapshot = live_snapshot_with_row(throughput);
    snapshot.rows[0].tokens_per_second = Some(row_speed);
    snapshot.combined = Some(row_speed);
    snapshot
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
fn the_island_hides_the_speed_text_when_the_switch_is_off() {
    let snapshot = live_snapshot_with_row(240.0);
    let on = collapsed_view(
        &snapshot,
        LimitRingMode::Off,
        OuterRing::FiveHour,
        true,
        IslandSpeedMode::Throughput,
        TimeMark::On,
    );
    assert_eq!(on.speed, "240 t/s");
    let off = collapsed_view(
        &snapshot,
        LimitRingMode::Off,
        OuterRing::FiveHour,
        false,
        IslandSpeedMode::Throughput,
        TimeMark::On,
    );
    assert_eq!(off.speed, "", "an off switch must cost no words");
    assert_eq!(off.running, on.running);
    assert_eq!(off.amount, on.amount);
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

#[test]
fn an_off_speed_switch_leaves_the_running_island_as_narrow_as_an_island_without_speed() {
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let snapshot = live_snapshot_with_row(240.0);
    show_settled(
        &island,
        &collapsed_view(
            &snapshot,
            LimitRingMode::Off,
            OuterRing::FiveHour,
            true,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        ),
    );
    crate::test_platform::render_last_window(ISLAND_W, ISLAND_H);
    let with_speed = island.get_island_width();
    show_settled(
        &island,
        &collapsed_view(
            &snapshot,
            LimitRingMode::Off,
            OuterRing::FiveHour,
            false,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        ),
    );
    crate::test_platform::render_last_window(ISLAND_W, ISLAND_H);
    let off_width = island.get_island_width();
    assert!(
        with_speed > off_width,
        "the speed text costs no room even when it is shown: {with_speed} vs {off_width}"
    );
    let mut no_live = snapshot.clone();
    no_live.live_tokens_per_second = None;
    show_settled(
        &island,
        &collapsed_view(
            &no_live,
            LimitRingMode::Off,
            OuterRing::FiveHour,
            true,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        ),
    );
    crate::test_platform::render_last_window(ISLAND_W, ISLAND_H);
    assert!(
        (island.get_island_width() - off_width).abs() < 0.01,
        "an off switch leaves {}px of padding: an island that never measured speed is \
         {}px wide",
        island.get_island_width() - off_width,
        island.get_island_width()
    );
}

#[test]
fn the_collapsed_island_is_the_same_width_whatever_the_speed_shows() {
    let shown: Vec<(String, f32, f32)> = [
        "7 t/s", "42 t/s", "999 t/s", "9.9k t/s", "1.0k t/s", "10k t/s",
    ]
    .into_iter()
    .map(|speed| {
        let island = island_showing_speed(speed);
        (
            speed.to_string(),
            island.get_island_width(),
            island.get_speed_slot_width(),
        )
    })
    .collect();
    let first = &shown[0];
    assert!(first.2 > 0.0, "a shown speed takes room");
    for (speed, width, slot) in &shown {
        assert!(
            (width - first.1).abs() < 0.01,
            "\"{speed}\" changed the island's width: {width} vs {}",
            first.1
        );
        assert!(
            (slot - first.2).abs() < 0.01,
            "\"{speed}\" changed the speed slot: {slot} vs {}",
            first.2
        );
    }
}

#[test]
fn a_three_digit_speed_sits_one_plain_gap_after_the_count() {
    let island = island_showing_speed("999 t/s");
    let buffer = crate::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
    let width = ISLAND_W as usize;
    let from = island.get_amount_x().ceil() as usize;
    let to = island.get_ring_x().floor() as usize;
    let column_has = |x: usize, test: &dyn Fn(u8, u8, u8) -> bool| {
        (0..ISLAND_H as usize).any(|y| {
            let pixel = &buffer[y * width + x];
            test(pixel.r, pixel.g, pixel.b)
        })
    };
    let grey = |r: u8, g: u8, b: u8| r.max(g).max(b) > 90 && r.max(g).max(b) - r.min(g).min(b) < 24;
    let speed = |r: u8, _: u8, b: u8| {
        (b > 150 && b.saturating_sub(r) > 60) || (r > 150 && r.saturating_sub(b) > 100)
    };
    let speed_start = (from..to)
        .find(|x| column_has(*x, &speed))
        .expect("the speed is drawn between the amount and the ring");
    let count_end = (from..speed_start)
        .rev()
        .find(|x| column_has(*x, &grey))
        .expect("the count is drawn before the speed");
    let gap = speed_start - count_end - 1;
    assert!(
        gap <= 11,
        "\"×2\" and \"⚡ 999 t/s\" stand {gap}px apart: the speed slot reserves room no shown speed uses"
    );
}

#[test]
fn the_amount_and_the_ring_stand_still_while_only_the_speed_changes() {
    let narrow = island_showing_speed("7 t/s");
    let amount_x = narrow.get_amount_x();
    let ring_x = narrow.get_ring_x();
    let wide = island_showing_speed("9.9k t/s");
    assert!(
        amount_x > 0.0 && ring_x > amount_x,
        "the island must draw the amount before the ring: {amount_x} vs {ring_x}"
    );
    assert!(
        (amount_x - wide.get_amount_x()).abs() < 0.01,
        "the amount slid while only the speed changed: {amount_x} vs {}",
        wide.get_amount_x()
    );
    assert!(
        (ring_x - wide.get_ring_x()).abs() < 0.01,
        "the ring slid while only the speed changed: {ring_x} vs {}",
        wide.get_ring_x()
    );
}

#[test]
fn a_speed_that_goes_away_fades_its_slot_over_several_frames() {
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let odometers = IslandOdometers::default();
    odometers.show_collapsed(&island, &running_view_showing("240 t/s"));
    island.set_running_presence(1.0);
    island.set_speed_presence(1.0);
    settle_island();
    let full = island.get_speed_slot_width();
    let ink_full = speed_slot_ink(&island);
    assert!(ink_full > 0, "the shown speed paints no digits in the slot");
    let mut gone = running_view_showing("240 t/s");
    gone.speed.clear();
    odometers.show_collapsed(&island, &gone);
    let mut widths = Vec::new();
    let mut opacities = Vec::new();
    let mut inks = Vec::new();
    for step in presence_steps(1.0, 0.0) {
        island.set_speed_presence(step);
        crate::test_platform::render_last_window(ISLAND_W, ISLAND_H);
        widths.push(island.get_speed_slot_width());
        opacities.push(island.get_speed_slot_opacity());
        inks.push(speed_slot_ink(&island));
    }
    assert_eq!(widths.first().copied(), Some(full));
    assert_eq!(widths.last().copied(), Some(0.0), "the slot must end gone");
    let inside = widths
        .iter()
        .filter(|width| **width > 0.01 && **width < full - 0.01)
        .count();
    assert!(
        inside >= 3,
        "the slot collapsed in too few frames: {widths:?} of {full}"
    );
    let fall = widths
        .windows(2)
        .map(|pair| pair[0] - pair[1])
        .fold(0.0, f32::max);
    assert!(
        fall <= full * 0.6,
        "one frame closed {fall} of the {full} the slot held: {widths:?}"
    );
    assert!(
        opacities
            .iter()
            .any(|opacity| *opacity > 0.0 && *opacity < 1.0),
        "the slot never faded: {opacities:?}"
    );
    let peak_ink = inks.iter().copied().max().unwrap_or(0);
    assert!(
        peak_ink * 3 >= ink_full * 2,
        "the fading slot lost its last speed: the brightest frame painted \
         {peak_ink} of the {ink_full} lit pixels a shown speed costs"
    );
    assert_eq!(
        inks.last().copied(),
        Some(0),
        "the gone slot still paints digits"
    );
}

fn speed_slot_ink(island: &IslandWindow) -> usize {
    let buffer = crate::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
    let left = island.get_island_x().floor() as usize;
    let right = (island.get_island_x() + island.get_island_width()).ceil() as usize;
    let top = island.get_island_y().floor() as usize;
    let bottom = (island.get_island_y() + island.get_island_height()).ceil() as usize;
    buffer
        .iter()
        .enumerate()
        .filter(|(index, pixel)| {
            let x = index % ISLAND_W as usize;
            let y = index / ISLAND_W as usize;
            x >= left
                && x < right
                && y >= top
                && y < bottom
                && pixel.b > 80
                && i16::from(pixel.b) - i16::from(pixel.r) > 40
                && pixel.g > 60
        })
        .count()
}

#[test]
fn twin_rows_keep_their_own_odometers_when_they_swap_places() {
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    island.set_expansion(1.0);
    let odometers = IslandOdometers::default();
    let mut one = running_row("twin");
    one.id = "one".to_string();
    one.cost_usd = 1.0;
    let mut two = running_row("twin");
    two.id = "two".to_string();
    two.cost_usd = 9.0;
    odometers.show_expanded(
        &island,
        &expanded(vec![one.clone(), two.clone()], Vec::new()),
    );
    settle_island();
    let one_before = odometers.row_cost_identity(0).expect("the first row");
    let two_before = odometers.row_cost_identity(1).expect("the second row");
    assert_ne!(one_before, two_before, "the twins share one odometer");
    odometers.show_expanded(&island, &expanded(vec![two, one], Vec::new()));
    settle_island();
    assert_eq!(
        odometers.row_cost_identity(0),
        Some(two_before),
        "the swapped rows changed odometers instead of places"
    );
    assert_eq!(
        odometers.row_cost_identity(1),
        Some(one_before),
        "the swapped rows changed odometers instead of places"
    );
}

impl IslandOdometers {
    fn row_cost_identity(&self, index: usize) -> Option<ModelRc<OdometerGlyph>> {
        self.held.borrow().get(index).map(|row| row.cost.glyphs())
    }

    fn flip_running(&self) -> bool {
        self.flip.borrow().running
    }

    fn stop_flip(&self) {
        self.flip.borrow().timer.stop();
    }
}

#[test]
fn a_speed_that_appears_grows_its_slot_over_several_frames() {
    let settled = island_showing_speed("240 t/s");
    let full = settled.get_island_width();
    let island = island_showing_speed("");
    let base = island.get_island_width();
    island.set_speed("240 t/s".into());
    let mut widths = Vec::new();
    for step in presence_steps(0.0, 1.0) {
        island.set_speed_presence(step);
        crate::test_platform::render_last_window(ISLAND_W, ISLAND_H);
        widths.push(island.get_island_width());
    }
    assert!(
        (widths[0] - base).abs() < 0.01,
        "the slot opened a room at once: {widths:?} from {base}"
    );
    assert!(
        (widths[widths.len() - 1] - full).abs() < 0.01,
        "the settled island is not the width the speed costs: {} vs {full}",
        widths[widths.len() - 1]
    );
    let inside = widths
        .iter()
        .filter(|width| **width > base + 0.01 && **width < full - 0.01)
        .count();
    assert!(
        inside >= 3,
        "the slot appeared in too few frames: {widths:?} between {base} and {full}"
    );
}

#[test]
fn the_end_of_work_narrows_the_island_without_a_jump() {
    let island = island_showing_speed("240 t/s");
    island.set_running(false);
    island.set_speed("".into());
    let mut widths = Vec::new();
    let mut amounts = Vec::new();
    let mut rings = Vec::new();
    let mut words = Vec::new();
    for step in presence_steps(1.0, 0.0) {
        island.set_running_presence(step);
        island.set_speed_presence(step);
        crate::test_platform::render_last_window(ISLAND_W, ISLAND_H);
        widths.push(island.get_island_width());
        amounts.push(island.get_amount_x());
        rings.push(island.get_ring_x());
        words.push(island.get_speed_shown_text().to_string());
    }
    assert_no_jump("the island width", &widths);
    assert_no_jump("the amount", &amounts);
    assert_no_jump("the ring", &rings);
    assert!(
        words[..4].iter().all(|word| word == "⚡ 240 t/s"),
        "the speed went blank before the island finished narrowing: {words:?}"
    );
}

const MID_ROLL: Duration = Duration::from_millis(140);
const SETTLE: Duration = Duration::from_millis(560);
const REST_ISLAND_WIDTH: f32 = 207.0;
const REST_SPEED_SLOT: f32 = 58.0;

fn settle_island() {
    std::thread::sleep(SETTLE);
    slint::platform::update_timers_and_animations();
    crate::test_platform::render_last_window(ISLAND_W, ISLAND_H);
}

fn amount_view(amount: &str) -> CollapsedView {
    CollapsedView {
        running: false,
        amount: amount.to_string(),
        speed: String::new(),
        count: 0,
        providers: Vec::new(),
        ring_visible: false,
        has_inner: false,
        outer_ring: None,
        inner_ring: None,
    }
}

fn amount_cell(island: &IslandWindow, index: usize) -> Vec<u8> {
    let buffer = crate::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
    let left =
        (island.get_amount_x() + index as f32 * island.get_amount_digit_width()).round() as usize;
    let right = (island.get_amount_x() + (index + 1) as f32 * island.get_amount_digit_width())
        .ceil() as usize;
    let top = island.get_amount_y().round() as usize;
    let bottom = top + island.get_amount_digit_height().ceil() as usize;
    let mut region = Vec::new();
    for y in top..bottom {
        for x in left..right {
            let pixel = buffer[y * ISLAND_W as usize + x];
            for byte in [pixel.r, pixel.g, pixel.b] {
                region.push(byte);
            }
        }
    }
    region
}

fn row_cost_band(island: &IslandWindow, index: usize) -> Vec<u8> {
    let buffer = crate::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
    let content_right = (island.get_island_x() + island.get_island_width() - 14.0).round() as usize;
    let top = (island.get_island_y() + 51.0 + index as f32 * 28.0).round() as usize;
    let mut band = Vec::new();
    for y in top..top + 22 {
        for x in content_right - 64..content_right {
            let pixel = buffer[y * ISLAND_W as usize + x];
            for byte in [pixel.r, pixel.g, pixel.b] {
                band.push(byte);
            }
        }
    }
    band
}

#[test]
fn the_collapsed_amount_rolls_its_changed_digit_and_holds_its_width() {
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let odometers = IslandOdometers::default();
    odometers.show_collapsed(&island, &amount_view("9999"));
    settle_island();
    let right_before = amount_cell(&island, 3);
    let left_before = amount_cell(&island, 0);
    let width_before = island.get_island_width();
    assert!(right_before.iter().any(|byte| *byte > 0));
    odometers.show_collapsed(&island, &amount_view("9998"));
    std::thread::sleep(MID_ROLL);
    slint::platform::update_timers_and_animations();
    let rolling = amount_cell(&island, 3);
    let width_mid = island.get_island_width();
    settle_island();
    let landed = amount_cell(&island, 3);
    let width_settled = island.get_island_width();
    let unchanged_after = amount_cell(&island, 0);
    let reference = IslandWindow::new().expect("reference island");
    let reference_odometers = IslandOdometers::default();
    reference_odometers.show_collapsed(&reference, &amount_view("9998"));
    settle_island();
    let target = amount_cell(&reference, 3);
    assert_ne!(right_before, target, "8 and 9 must not render alike");
    assert_ne!(rolling, right_before, "the changed digit never moved");
    assert_ne!(
        rolling, landed,
        "the changed digit jumped straight to the target"
    );
    assert_eq!(landed, target, "the drum did not land on 8");
    assert_eq!(
        unchanged_after, left_before,
        "an unchanged digit moved while its sibling rolled"
    );
    assert!(
        (width_mid - width_before).abs() < 0.01 && (width_settled - width_before).abs() < 0.01,
        "the island width jumped over the roll: {width_before}, {width_mid}, {width_settled}"
    );
}

#[test]
fn the_collapsed_amount_sits_level_with_the_ring() {
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let odometers = IslandOdometers::default();
    odometers.show_collapsed(&island, &running_view_showing(""));
    island.set_running_presence(1.0);
    island.set_speed_presence(0.0);
    settle_island();
    let buffer = crate::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
    let left = island.get_amount_x().floor() as usize;
    let right = (island.get_amount_x() + island.get_amount_digit_width() * 6.0).ceil() as usize;
    let white = |x: usize, y: usize| {
        let pixel = &buffer[y * ISLAND_W as usize + x];
        pixel.r > 200 && pixel.g > 200 && pixel.b > 200
    };
    let rows: Vec<usize> = (0..ISLAND_H as usize)
        .filter(|&y| (left..right).any(|x| white(x, y)))
        .collect();
    let first = *rows.first().expect("the amount paints nothing");
    let last = *rows.last().expect("the amount paints nothing");
    let centre = (first + last) as f32 / 2.0;
    let ring_centre = island.get_island_y() + island.get_collapsed_height() / 2.0;
    assert!(
        (centre - ring_centre).abs() <= 1.0,
        "the amount ink runs y {first}..{last} (centre {centre}) while the ring is centred \
         at y={ring_centre}"
    );
}

#[test]
fn a_row_keeps_its_odometer_across_snapshots_and_a_new_row_shows_without_rolling() {
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    island.set_expansion(1.0);
    let odometers = IslandOdometers::default();
    let first = expanded(vec![running_row("keep")], Vec::new());
    odometers.show_expanded(&island, &first);
    settle_island();
    let identity_before = odometers
        .row_cost_identity(0)
        .expect("the first snapshot shows a row");
    let band_before = row_cost_band(&island, 0);
    assert!(band_before.iter().any(|byte| *byte > 0));
    let mut again = first.clone();
    again.rows[0].cost = "$1.23".into();
    again.rows.push(row_view(
        &running_row("extra"),
        false,
        utc("2026-11-25T06:20:00Z"),
        RowOptions::default(),
    ));
    odometers.show_expanded(&island, &again);
    std::thread::sleep(MID_ROLL);
    slint::platform::update_timers_and_animations();
    let band_rolling = row_cost_band(&island, 0);
    let extra_rolling = row_cost_band(&island, 1);
    settle_island();
    let band_landed = row_cost_band(&island, 0);
    let extra_landed = row_cost_band(&island, 1);
    assert_eq!(
        odometers.row_cost_identity(0),
        Some(identity_before),
        "the row got a new odometer between snapshots"
    );
    assert_ne!(band_rolling, band_before, "the row's cost never moved");
    assert_ne!(
        band_rolling, band_landed,
        "the row's cost jumped to the target"
    );
    assert_eq!(
        extra_rolling, extra_landed,
        "a brand-new row rolled its numbers"
    );
    let reference = IslandWindow::new().expect("reference island");
    reference.set_expansion(1.0);
    let reference_odometers = IslandOdometers::default();
    reference_odometers.show_expanded(&reference, &again);
    settle_island();
    assert_eq!(
        row_cost_band(&reference, 0),
        band_landed,
        "the row's cost did not land on its new value"
    );
}

#[test]
fn the_island_at_rest_keeps_the_reviewed_width_and_speed_slot() {
    let island = island_showing_speed("240 t/s");
    let width = island.get_island_width();
    let slot = island.get_speed_slot_width();
    assert!(
        (slot - REST_SPEED_SLOT).abs() < 0.01,
        "the speed slot left its reviewed {REST_SPEED_SLOT} px: {slot}"
    );
    assert!(
        (width - REST_ISLAND_WIDTH).abs() < 0.01,
        "the island's resting width moved off the reviewed {REST_ISLAND_WIDTH} px: {width}"
    );
}

fn island_showing_speed(speed: &str) -> IslandWindow {
    let island = crate::test_platform::island_in_bundled_font();
    show_settled(&island, &running_view_showing(speed));
    crate::test_platform::render_last_window(ISLAND_W, ISLAND_H);
    island
}

#[test]
fn the_bundled_font_draws_other_pixels_than_a_missing_family() {
    let bundled = rest_pixels_in(crate::test_platform::BUNDLED_FAMILY);
    let missing = rest_pixels_in("No Such Family");
    assert!(
        bundled != missing,
        "the island drew the same pixels in the bundled font as in a missing family"
    );
}

fn rest_pixels_in(family: &str) -> Vec<slint::Rgb8Pixel> {
    let island = crate::test_platform::island_in_bundled_font();
    island.global::<crate::AppFont>().set_family(family.into());
    show_settled(&island, &running_view_showing("240 t/s"));
    crate::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H)
}

fn running_view_showing(speed: &str) -> CollapsedView {
    CollapsedView {
        running: true,
        amount: "$46.18".to_string(),
        speed: speed.to_string(),
        count: 2,
        providers: vec![Provider::Claude.key().to_string()],
        ring_visible: true,
        has_inner: false,
        outer_ring: Some(ring_view(37.5)),
        inner_ring: None,
    }
}

fn show_settled(island: &IslandWindow, view: &CollapsedView) {
    show_collapsed(island, view);
    island.set_running_presence(presence_target(view.running));
    island.set_speed_presence(presence_target(!view.speed.is_empty()));
}

fn presence_steps(from: f32, to: f32) -> Vec<f32> {
    let start = Instant::now();
    let mut motion = SpringValue::new(from);
    motion.retarget(to, start);
    let mut steps = Vec::new();
    let mut elapsed = Duration::ZERO;
    loop {
        let (value, moves) = presence_frame(&mut motion, start + elapsed);
        steps.push(value);
        if moves {
            elapsed += PRESENCE_SAMPLE;
        } else {
            return steps;
        }
    }
}

fn assert_no_jump(name: &str, series: &[f32]) {
    let total = (series[series.len() - 1] - series[0]).abs();
    let widest = series
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).abs())
        .fold(0.0, f32::max);
    assert!(
        total < 0.01 || widest <= total * 0.4,
        "{name} moved {widest} in one frame of a {total} change: {series:?}"
    );
}

const PRESENCE_SAMPLE: Duration = Duration::from_millis(50);

#[test]
fn the_display_switches_answer_for_the_whole_view() {
    let mut snapshot = live_snapshot_with_row(240.0);
    let month = month_snapshot(&[("opus", 40.0)], &[("Claude", 40.0)]);
    snapshot.month_usd = month.month_usd;
    snapshot.month_models = month.month_models;
    snapshot.month_agents = month.month_agents;
    let now = utc("2026-11-25T06:20:00Z");
    let switches = switches(
        ShareRings::Off,
        SharePeriod::Month,
        LimitRingMode::Both,
        OuterRing::FiveHour,
        false,
    );
    let (collapsed, expanded) = switches.views(&snapshot, now);
    assert_eq!(collapsed.speed, "");
    assert_eq!(expanded.rows[0].speed.to_string(), "");
    assert!(!expanded.shares_visible, "the off rings show nothing");
    switches.speed.set_shown(true);
    switches
        .speed
        .choices()
        .set(&SHARE_RINGS, ShareRings::Money);
    let (collapsed, expanded) = switches.views(&snapshot, now);
    assert_eq!(collapsed.speed, "240 t/s");
    assert_eq!(expanded.rows[0].speed.to_string(), "240 t/s");
    assert!(expanded.shares_visible, "the money rings draw at once");
}

#[test]
fn the_limit_ring_switches_answer_for_the_island() {
    let snapshot = snapshot(Collapsed::Idle { usd: Some(1.0) }, two_windows());
    let now = utc("2026-11-25T06:20:00Z");
    let five_outside = switches(
        ShareRings::Off,
        SharePeriod::Week,
        LimitRingMode::Both,
        OuterRing::FiveHour,
        false,
    );
    let (collapsed, _) = five_outside.views(&snapshot, now);
    assert!(collapsed.ring_visible);
    assert!(collapsed.has_inner, "the both mode draws two rings");
    assert_eq!(
        ring_at(96.0),
        (
            collapsed.outer_ring.unwrap().left_percent,
            collapsed.outer_ring.unwrap().tone
        )
    );
    assert_eq!(
        ring_at(30.0),
        (
            collapsed.inner_ring.unwrap().left_percent,
            collapsed.inner_ring.unwrap().tone
        )
    );
    let week_outside = switches(
        ShareRings::Off,
        SharePeriod::Week,
        LimitRingMode::Both,
        OuterRing::Week,
        false,
    );
    let (collapsed, _) = week_outside.views(&snapshot, now);
    assert_eq!(
        ring_at(30.0),
        (
            collapsed.outer_ring.unwrap().left_percent,
            collapsed.outer_ring.unwrap().tone
        )
    );
    assert_eq!(
        ring_at(96.0),
        (
            collapsed.inner_ring.unwrap().left_percent,
            collapsed.inner_ring.unwrap().tone
        )
    );
    let off = switches(
        ShareRings::Off,
        SharePeriod::Week,
        LimitRingMode::Off,
        OuterRing::FiveHour,
        false,
    );
    let (collapsed, _) = off.views(&snapshot, now);
    assert!(
        !collapsed.ring_visible,
        "the off switch hides the rings at once"
    );
}

#[test]
fn the_display_switches_start_where_the_settings_file_said() {
    let settings = Settings {
        share_rings: ShareRings::Tokens,
        share_period: SharePeriod::Month,
        limit_ring: LimitRingMode::Fuller,
        outer_ring: OuterRing::Week,
        show_speed: true,
        ..Settings::default()
    };
    let switches = DisplaySwitches::new(SpeedWindowSwitches::from_settings(&settings));
    assert_eq!(
        switches.speed.choices().get(&SHARE_RINGS),
        ShareRings::Tokens
    );
    assert_eq!(
        switches.speed.choices().get(&SHARE_PERIOD),
        SharePeriod::Month
    );
    assert_eq!(
        switches.speed.choices().get(&LIMIT_RING),
        LimitRingMode::Fuller
    );
    assert_eq!(switches.speed.choices().get(&OUTER_RING), OuterRing::Week);
    assert!(switches.speed.shown());
}

#[test]
fn display_and_data_sides_share_one_choice_store() {
    let data = SpeedWindowSwitches::default();
    let display = DisplaySwitches::new(data.clone());
    let display_clone = display.clone();
    display_clone
        .speed
        .choices()
        .set(&SHARE_RINGS, ShareRings::Tokens);
    assert_eq!(data.choices().get(&SHARE_RINGS), ShareRings::Tokens);
    data.choices().set(&TIME_MARK, TimeMark::Off);
    assert_eq!(display.speed.choices().get(&TIME_MARK), TimeMark::Off);
}

fn limits_of(five: Option<f64>, week: Option<f64>) -> LimitRings {
    let five = five.map(ring);
    let week = week.map(week_ring);
    let fuller = match (&five, &week) {
        (Some(a), Some(b)) if b.used_percent > a.used_percent => Some(b.clone()),
        (Some(a), _) => Some(a.clone()),
        (None, other) => other.clone(),
    };
    LimitRings {
        five_hour: five,
        week,
        fuller,
    }
}

const ISLAND_W: u32 = 640;
const ISLAND_H: u32 = 200;

fn ring_box(island: &IslandWindow, has_inner: bool) -> (usize, usize, usize) {
    let size = if has_inner { 22.0 } else { 18.0 };
    let centre_x = island.get_island_x() + island.get_island_width() - 10.0 - size / 2.0;
    let centre_y = island.get_island_y() + island.get_island_height() / 2.0;
    let left = (centre_x - size / 2.0 - 1.0).floor() as usize;
    let top = (centre_y - size / 2.0 - 1.0).floor() as usize;
    (left, top, size as usize + 2)
}

fn ring_box_hash(island: &IslandWindow, view: &CollapsedView) -> u64 {
    show_collapsed(island, view);
    island.set_ring_refreshing(false);
    let buffer = crate::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
    let (left, top, span) = ring_box(island, view.has_inner);
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for y in top..top + span {
        for x in left..left + span {
            let pixel = buffer[y * ISLAND_W as usize + x];
            for byte in [pixel.r, pixel.g, pixel.b] {
                hash ^= byte as u64;
                hash = hash.wrapping_mul(0x0100_0000_01b3);
            }
        }
    }
    hash
}

fn spinner_pixels_in_ring_box(island: &IslandWindow, has_inner: bool) -> usize {
    let buffer = crate::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
    let (left, top, span) = ring_box(island, has_inner);
    buffer
        .iter()
        .enumerate()
        .filter(|(index, pixel)| {
            let x = index % ISLAND_W as usize;
            let y = index / ISLAND_W as usize;
            x >= left
                && x < left + span
                && y >= top
                && y < top + span
                && pixel.r > 200
                && pixel.g > 200
                && pixel.b > 200
        })
        .count()
}

#[cfg(not(target_os = "macos"))]
const REVIEWED_RING_HASHES: [u64; 6] = [
    9581221551128512695,
    7900559581390480391,
    103765878657306444,
    11067685004495260054,
    296230036905863138,
    15387453942751356160,
];

#[cfg(target_os = "macos")]
const REVIEWED_RING_HASHES: [u64; 6] = [
    9581221551128512695,
    12522216949780266969,
    5613370663921420572,
    7253383432014609989,
    4824711115319134310,
    5092216983830981495,
];

#[test]
fn the_island_rings_render_the_reviewed_pixels() {
    let island = crate::test_platform::island_in_bundled_font();
    let cases = [
        (
            "both 5h danger week calm",
            limits_of(Some(96.0), Some(30.0)),
            LimitRingMode::Both,
            OuterRing::FiveHour,
        ),
        (
            "both 5h calm week warning",
            limits_of(Some(20.0), Some(80.0)),
            LimitRingMode::Both,
            OuterRing::FiveHour,
        ),
        (
            "both swapped",
            limits_of(Some(20.0), Some(80.0)),
            LimitRingMode::Both,
            OuterRing::Week,
        ),
        (
            "both inner unknown",
            limits_of(Some(40.0), None),
            LimitRingMode::Both,
            OuterRing::FiveHour,
        ),
        (
            "fuller",
            limits_of(Some(40.0), Some(80.0)),
            LimitRingMode::Fuller,
            OuterRing::FiveHour,
        ),
        (
            "week",
            limits_of(Some(40.0), Some(10.0)),
            LimitRingMode::Week,
            OuterRing::FiveHour,
        ),
    ];
    let mut found = Vec::new();
    for (label, rings, mode, outer) in cases {
        let snapshot = snapshot(Collapsed::Idle { usd: Some(1.0) }, rings);
        let view = collapsed_view(
            &snapshot,
            mode,
            outer,
            false,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        );
        found.push((label, ring_box_hash(&island, &view)));
    }
    eprintln!("k10 ring hashes: {found:?}");
    let changed: Vec<&str> = found
        .iter()
        .zip(REVIEWED_RING_HASHES)
        .filter(|(now, then)| now.1 != *then)
        .map(|(now, _)| now.0)
        .collect();
    assert!(
        changed.is_empty(),
        "the island ring render changed for {changed:?}"
    );
    let snapshot = snapshot(
        Collapsed::Idle { usd: Some(1.0) },
        limits_of(Some(40.0), Some(10.0)),
    );
    show_collapsed(
        &island,
        &collapsed_view(
            &snapshot,
            LimitRingMode::Both,
            OuterRing::FiveHour,
            false,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        ),
    );
    island.set_ring_refreshing(true);
    let spinner = spinner_pixels_in_ring_box(&island, true);
    assert!(
        spinner > 0,
        "no spinner while refreshing with both limits known"
    );
}

fn ring_mark_view(time_left: f64) -> CollapsedView {
    let mut five = ring(50.0);
    five.time_left_percent = time_left;
    collapsed_view(
        &snapshot(
            Collapsed::Idle { usd: Some(1.0) },
            LimitRings {
                five_hour: None,
                week: None,
                fuller: Some(five),
            },
        ),
        LimitRingMode::Fuller,
        OuterRing::FiveHour,
        false,
        IslandSpeedMode::Throughput,
        TimeMark::On,
    )
}

fn white_ring_angles(sample: &RingSample) -> Vec<f32> {
    sample
        .points()
        .iter()
        .filter(|point| {
            let pixel = sample.at(point);
            point.radius >= 6.0 && point.radius < 9.0 && pixel.r > 150 && pixel.b > 100
        })
        .map(|point| point.angle)
        .collect()
}

fn angle_distance(from: f32, to: f32) -> f32 {
    (from - to).abs().min(360.0 - (from - to).abs())
}

fn is_soft_white_mark(pixel: slint::Rgb8Pixel) -> bool {
    pixel.r.abs_diff(0xf2) <= 8 && pixel.g.abs_diff(0xf2) <= 8 && pixel.b.abs_diff(0xf7) <= 8
}

fn mark_render_view(mode: LimitRingMode) -> CollapsedView {
    let mut five = ring(60.0);
    five.time_left_percent = 25.0;
    let mut week = week_ring(20.0);
    week.time_left_percent = 90.0;
    collapsed_view(
        &snapshot(
            Collapsed::Idle { usd: Some(46.18) },
            LimitRings {
                five_hour: Some(five.clone()),
                week: Some(week),
                fuller: Some(five),
            },
        ),
        mode,
        OuterRing::FiveHour,
        false,
        IslandSpeedMode::Throughput,
        TimeMark::On,
    )
}

#[test]
fn a_time_mark_inside_a_white_remaining_arc_is_drawn_in_soft_white() {
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let mut five = ring(20.0);
    five.time_left_percent = 25.0;
    let view = collapsed_view(
        &snapshot(
            Collapsed::Idle { usd: Some(1.0) },
            LimitRings {
                five_hour: None,
                week: None,
                fuller: Some(five),
            },
        ),
        LimitRingMode::Fuller,
        OuterRing::FiveHour,
        false,
        IslandSpeedMode::Throughput,
        TimeMark::On,
    );
    for scale in [1.0f32, 1.25, 1.5] {
        let sample = ring_sample(&island, &view, scale, 0);
        let band: Vec<RingPoint> = sample
            .points()
            .into_iter()
            .filter(|point| point.radius >= 6.5 && point.radius < 8.5)
            .collect();
        let lit = |pixel: slint::Rgb8Pixel| pixel.r.max(pixel.g) > 150;
        let mark_drawn = band
            .iter()
            .filter(|point| angle_distance(point.angle, 270.0) <= 4.0)
            .any(|point| is_soft_white_mark(sample.at(point)));
        let arc_around = [250.0, 290.0].iter().all(|angle| {
            band.iter()
                .filter(|point| angle_distance(point.angle, *angle) <= 3.0)
                .any(|point| lit(sample.at(point)))
        });
        assert!(
            mark_drawn && arc_around,
            "at an under pace the soft white mark must sit on the arc at 270 degrees (scale {scale}): mark {mark_drawn}, arc {arc_around}"
        );
    }
}

#[test]
fn a_time_mark_on_the_round_cap_of_a_white_arc_is_drawn_in_soft_white() {
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let mut five = ring(20.0);
    five.time_left_percent = 81.0;
    let view = collapsed_view(
        &snapshot(
            Collapsed::Idle { usd: Some(1.0) },
            LimitRings {
                five_hour: None,
                week: None,
                fuller: Some(five),
            },
        ),
        LimitRingMode::Fuller,
        OuterRing::FiveHour,
        false,
        IslandSpeedMode::Throughput,
        TimeMark::On,
    );
    for scale in [1.0f32, 1.5] {
        let sample = ring_sample(&island, &view, scale, 0);
        let mark_drawn = sample
            .points()
            .iter()
            .filter(|point| point.radius >= 6.5 && point.radius < 8.5)
            .filter(|point| angle_distance(point.angle, 68.4) <= 4.0)
            .any(|point| is_soft_white_mark(sample.at(point)));
        assert!(
            mark_drawn,
            "a mark just past the end of the white arc sits on its round cap and must be drawn soft white (scale {scale})"
        );
    }
}

fn time_mark_view(used: f64, time_left: f64, has_inner: bool, mark: TimeMark) -> CollapsedView {
    let mut five = ring(used);
    five.time_left_percent = time_left;
    let rings = if has_inner {
        let mut week = week_ring(used);
        week.time_left_percent = time_left;
        LimitRings {
            five_hour: Some(five.clone()),
            week: Some(week),
            fuller: Some(five),
        }
    } else {
        LimitRings {
            five_hour: None,
            week: None,
            fuller: Some(five),
        }
    };
    collapsed_view(
        &snapshot(Collapsed::Idle { usd: Some(1.0) }, rings),
        if has_inner {
            LimitRingMode::Both
        } else {
            LimitRingMode::Fuller
        },
        OuterRing::FiveHour,
        false,
        IslandSpeedMode::Throughput,
        mark,
    )
}

fn mark_peak_diff(used: f64, time_left: f64, tone: i32, has_inner: bool, scale: f32) -> i32 {
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let view = |mark: TimeMark| time_mark_view(used, time_left, has_inner, mark);
    let marked = ring_sample(&island, &view(TimeMark::On), scale, tone);
    let bare = ring_sample(&island, &view(TimeMark::Off), scale, tone);
    let angle = (100.0 - time_left) as f32 / 100.0 * 360.0;
    let (low, high) = if has_inner { (4.0, 6.0) } else { (6.5, 8.5) };
    marked
        .points()
        .iter()
        .filter(|point| {
            point.radius >= low && point.radius < high && angle_distance(point.angle, angle) <= 6.0
        })
        .map(|point| {
            let a = marked.at(point);
            let b = bare.at(point);
            (i32::from(a.r) - i32::from(b.r))
                .abs()
                .max((i32::from(a.g) - i32::from(b.g)).abs())
                .max((i32::from(a.b) - i32::from(b.b)).abs())
        })
        .max()
        .unwrap_or(0)
}

#[test]
fn the_time_mark_stays_visible_wherever_it_sits_on_the_track() {
    for scale in [1.0f32, 1.25, 1.5] {
        for tone in [1, 2, 3, 4] {
            for has_inner in [false, true] {
                for &(used, time_left) in &[
                    (80.0, 10.0),
                    (80.0, 20.0),
                    (80.0, 21.0),
                    (80.0, 22.0),
                    (80.0, 23.0),
                    (80.0, 24.0),
                    (80.0, 25.0),
                    (80.0, 30.0),
                    (60.0, 40.0),
                    (60.0, 45.0),
                    (60.0, 97.0),
                    (60.0, 98.0),
                    (60.0, 99.0),
                    (100.0, 1.0),
                    (100.0, 3.0),
                    (100.0, 5.0),
                    (0.0, 50.0),
                ] {
                    let peak = mark_peak_diff(used, time_left, tone, has_inner, scale);
                    assert!(
                        peak >= 100,
                        "the mark over used {used} time left {time_left} at tone {tone} \
                         on the {} ring at scale {scale} differs from what is under it \
                         by only {peak} levels",
                        if has_inner { "inner" } else { "outer" },
                    );
                }
            }
        }
    }
}

#[test]
fn the_time_mark_draws_a_white_tick_only_at_the_time_left_angle() {
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    for scale in [1.0f32, 1.25, 1.5] {
        for (time_left, angle) in [(75.0, 90.0), (60.0, 144.0), (25.0, 270.0)] {
            let sample = ring_sample(&island, &ring_mark_view(time_left), scale, 1);
            let angles = white_ring_angles(&sample);
            assert!(
                angles
                    .iter()
                    .any(|found| angle_distance(*found, angle) <= 12.0),
                "no white tick near {angle} degrees (time left {time_left}%, scale {scale}): {angles:?}"
            );
            let strays: Vec<f32> = angles
                .iter()
                .filter(|found| angle_distance(**found, angle) > 12.0)
                .copied()
                .collect();
            assert!(
                strays.is_empty(),
                "white pixels away from the mark at {angle} degrees (scale {scale}): {strays:?}"
            );
        }
        let mut five = ring(50.0);
        five.time_left_percent = 25.0;
        let off = collapsed_view(
            &snapshot(
                Collapsed::Idle { usd: Some(1.0) },
                LimitRings {
                    five_hour: None,
                    week: None,
                    fuller: Some(five),
                },
            ),
            LimitRingMode::Fuller,
            OuterRing::FiveHour,
            false,
            IslandSpeedMode::Throughput,
            TimeMark::Off,
        );
        let sample = ring_sample(&island, &off, 1.0, 1);
        assert!(
            white_ring_angles(&sample).is_empty(),
            "the mark stayed in the island with the switch off"
        );
    }
}

#[test]
fn the_time_mark_is_out_while_the_ring_is_refreshing() {
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let view = mark_render_view(LimitRingMode::Both);
    for refreshing in [false, true] {
        island
            .window()
            .dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 1.0 });
        show_collapsed(&island, &view);
        island.set_ring_tone(1);
        island.set_ring_inner_tone(1);
        island.set_ring_refreshing(refreshing);
        let sample = render_ring(&island, &view, 1.0);
        let inner_ticks: Vec<f32> = sample
            .points()
            .iter()
            .filter(|point| {
                let pixel = sample.at(point);
                point.radius >= 4.2 && point.radius < 5.6 && pixel.r > 150 && pixel.b > 100
            })
            .map(|point| point.angle)
            .collect();
        if refreshing {
            island.set_ring_inner_mark_known(false);
            let unmarked = render_ring(&island, &view, 1.0);
            assert_eq!(
                sample.pixels, unmarked.pixels,
                "the inner tick stayed on the ring while refreshing"
            );
        } else {
            assert!(
                inner_ticks
                    .iter()
                    .any(|found| angle_distance(*found, 36.0) <= 12.0),
                "no inner tick near 36 degrees (week time left 90%): {inner_ticks:?}"
            );
        }
    }
}

#[test]
fn the_ring_view_carries_the_time_mark_and_hides_it_when_time_is_unknown() {
    let mut five = ring(60.0);
    five.time_left_percent = 62.5;
    assert_eq!(
        ring_marked(&five),
        RingView {
            left_percent: 40.0,
            tone: RingTone::OverPace,
            mark_percent: Some(62.5),
        }
    );
    assert_eq!(ring_marked(&ring(60.0)).mark_percent, None);
    let mut spent_time = ring(60.0);
    spent_time.time_left_percent = 0.0;
    assert_eq!(ring_marked(&spent_time).mark_percent, Some(0.0));
    let mut broken = ring(60.0);
    broken.time_left_percent = f64::NAN;
    assert_eq!(ring_marked(&broken).mark_percent, None);
}

#[test]
fn the_time_mark_switch_clears_the_marks_of_both_ring_sides() {
    let mut five = ring(60.0);
    five.time_left_percent = 25.0;
    let mut week = week_ring(20.0);
    week.time_left_percent = 40.0;
    let snapshot = snapshot(
        Collapsed::Idle { usd: Some(1.0) },
        LimitRings {
            five_hour: Some(five),
            week: Some(week),
            fuller: None,
        },
    );
    let on = collapsed_view(
        &snapshot,
        LimitRingMode::Both,
        OuterRing::FiveHour,
        false,
        IslandSpeedMode::Throughput,
        TimeMark::On,
    );
    assert_eq!(on.outer_ring.unwrap().mark_percent, Some(25.0));
    assert_eq!(on.inner_ring.unwrap().mark_percent, Some(40.0));
    let off = collapsed_view(
        &snapshot,
        LimitRingMode::Both,
        OuterRing::FiveHour,
        false,
        IslandSpeedMode::Throughput,
        TimeMark::Off,
    );
    assert_eq!(off.outer_ring.unwrap().mark_percent, None);
    assert_eq!(off.inner_ring.unwrap().mark_percent, None);
}

#[test]
fn the_spinner_shows_while_the_first_limits_load() {
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let snapshot = snapshot(Collapsed::Idle { usd: Some(0.0) }, LimitRings::default());
    for mode in [LimitRingMode::Both, LimitRingMode::Fuller] {
        show_collapsed(
            &island,
            &collapsed_view(
                &snapshot,
                mode,
                OuterRing::FiveHour,
                false,
                IslandSpeedMode::Throughput,
                TimeMark::On,
            ),
        );
        island.set_ring_refreshing(true);
        let found = spinner_pixels_in_ring_box(&island, mode == LimitRingMode::Both);
        assert!(
            found > 0,
            "no spinner while the first limits load in {mode:?}"
        );
    }
}

const INNER_BAND: (f32, f32) = (4.0, 7.0);

fn inner_band_pixels(sample: &RingSample) -> Vec<slint::Rgb8Pixel> {
    sample
        .points()
        .iter()
        .filter(|point| point.radius >= INNER_BAND.0 && point.radius < INNER_BAND.1)
        .map(|point| sample.at(point))
        .collect()
}

#[test]
fn the_inner_ring_spins_with_the_outer_one_while_the_limits_refresh() {
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let view = mark_render_view(LimitRingMode::Both);
    let fuller = draw_ring(&island, &view, 1.0, Some(60.0), Some(90.0), 0, true);
    let emptier = draw_ring(&island, &view, 1.0, Some(60.0), Some(20.0), 0, true);
    assert_eq!(
        inner_band_pixels(&fuller),
        inner_band_pixels(&emptier),
        "the inner ring showed its old limit while refreshing"
    );
    let spinner = inner_band_pixels(&fuller)
        .iter()
        .filter(|pixel| pixel.r > 200 && pixel.g > 200 && pixel.b > 200)
        .count();
    assert!(spinner > 0, "no spinner on the inner ring while refreshing");
}

fn count_hue(
    sample: &RingSample,
    band: (f32, f32),
    from: f32,
    to: f32,
    colour: (u8, u8, u8),
) -> usize {
    sample
        .points()
        .iter()
        .filter(|point| {
            point.radius >= band.0
                && point.radius < band.1
                && point.angle >= from
                && point.angle <= to
        })
        .filter(|point| {
            let pixel = sample.at(point);
            pixel.r.abs_diff(colour.0) <= 8
                && pixel.g.abs_diff(colour.1) <= 8
                && pixel.b.abs_diff(colour.2) <= 8
        })
        .count()
}

fn band_pixels(sample: &RingSample, band: (f32, f32)) -> Vec<slint::Rgb8Pixel> {
    sample
        .points()
        .iter()
        .filter(|point| point.radius >= band.0 && point.radius < band.1)
        .map(|point| sample.at(point))
        .collect()
}

#[test]
fn the_ring_wedges_the_overrun_between_the_mark_and_the_arc() {
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let view = mark_render_view(LimitRingMode::Both);
    let blended_outer = (139, 96, 30);
    let blended_inner = (102, 73, 28);
    let overrun = draw_ring(&island, &view, 1.0, Some(10.0), Some(40.0), 4, false);
    assert!(
        count_hue(&overrun, (8.5, 10.5), 273.0, 321.0, blended_outer) >= 8,
        "no translucent band between the outer mark at 270 degrees and the arc end at 324 degrees"
    );
    assert!(
        count_hue(&overrun, (4.2, 5.8), 41.0, 210.0, blended_inner) >= 10,
        "no translucent band between the inner mark at 36 degrees and the arc end at 216 degrees"
    );
    let on_pace = draw_ring(&island, &view, 1.0, Some(40.0), Some(95.0), 3, false);
    assert_eq!(
        count_hue(&on_pace, (8.5, 10.5), 12.0, 200.0, (46, 118, 65)),
        0,
        "the band covered track the limit has not spent ahead of its mark"
    );
    let refreshing = draw_ring(&island, &view, 1.0, Some(10.0), Some(40.0), 4, true);
    assert_eq!(
        count_hue(&refreshing, (8.5, 10.5), 273.0, 321.0, blended_outer),
        0,
        "the band stayed on the ring while it refreshes"
    );
    let unmarked = draw_ring(
        &island,
        &idle_view(LimitRingMode::Both, LimitRings::default()),
        1.0,
        Some(10.0),
        Some(40.0),
        4,
        false,
    );
    assert_eq!(
        count_hue(&unmarked, (8.5, 10.5), 273.0, 321.0, blended_outer),
        0,
        "the band was drawn without a time mark"
    );
    let wide = draw_ring(&island, &view, 1.0, Some(95.0), Some(30.0), 4, false);
    assert!(
        count_hue(&wide, (4.2, 5.8), 41.0, 245.0, blended_inner) >= 20,
        "the band over a quarter past its mark took the short way around"
    );
}

#[test]
fn the_inner_ring_darkens_the_risk_colours_of_warning_and_danger() {
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let view = idle_view(LimitRingMode::Both, LimitRings::default());
    let cases = [
        (1, (0xAD, 0x92, 0x07), (0xFF, 0xD6, 0x0A)),
        (2, (0xAD, 0x2F, 0x27), (0xFF, 0x45, 0x3A)),
    ];
    for (tone, deepened, plain) in cases {
        let sample = draw_ring(&island, &view, 1.0, Some(50.0), Some(50.0), tone, false);
        let inner = inner_band_pixels(&sample);
        assert!(
            inner.iter().any(|pixel| pixel.r.abs_diff(deepened.0) <= 8
                && pixel.g.abs_diff(deepened.1) <= 8
                && pixel.b.abs_diff(deepened.2) <= 8),
            "tone {tone} on the inner ring never reaches {deepened:?}"
        );
        assert!(
            inner.iter().all(|pixel| pixel.r <= 200),
            "tone {tone} still paints the inner ring with the plain outer colour {plain:?}"
        );
        let outer = band_pixels(&sample, (8.5, 10.5));
        assert!(
            outer.iter().any(|pixel| pixel.r.abs_diff(plain.0) <= 8
                && pixel.g.abs_diff(plain.1) <= 8
                && pixel.b.abs_diff(plain.2) <= 8),
            "tone {tone} on the outer ring is not the plain {plain:?}"
        );
    }
}

#[test]
fn a_custom_over_pace_colour_inks_the_ring_and_its_inner_one_is_the_deepened_one() {
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let colors = LimitColors {
        over_pace: Rgb::from_hex("#0A84FF").expect("a valid hex color"),
        ..DEFAULT_LIMIT_COLORS
    };
    crate::ring_palette::apply(&island, &limit_palette(RingStyle::Custom, Some(&colors)));
    let view = idle_view(LimitRingMode::Both, LimitRings::default());

    let sample = draw_ring(&island, &view, 1.0, Some(50.0), Some(50.0), 4, false);

    let plain = (0x0A, 0x84, 0xFF);
    let outer = band_pixels(&sample, (8.5, 10.5));
    assert!(
        outer.iter().any(|pixel| pixel.r.abs_diff(plain.0) <= 8
            && pixel.g.abs_diff(plain.1) <= 8
            && pixel.b.abs_diff(plain.2) <= 8),
        "the over-pace outer ring never reaches the custom {plain:?}"
    );
    let deepened = (0x07, 0x5A, 0xAD);
    let inner = inner_band_pixels(&sample);
    assert!(
        inner.iter().any(|pixel| pixel.r.abs_diff(deepened.0) <= 8
            && pixel.g.abs_diff(deepened.1) <= 8
            && pixel.b.abs_diff(deepened.2) <= 8),
        "the over-pace inner ring never reaches {deepened:?}, the custom colour deepened"
    );
}

use slint::ComponentHandle;
use slint::platform::WindowEvent;
use slint::private_unstable_api::re_exports::{BuiltInMouseCursor, MouseCursorInner};

const TRACK_R: f32 = 44.0;
const OVERFLOW_LIMIT: usize = 16;
const UNCOVERED_LIMIT: usize = 20;
const MAX_EMPTY_SPEED_GAP: usize = 19;

fn columns_with(buffer: &[slint::Rgb8Pixel], colour: (u8, u8, u8), tolerance: u8) -> Vec<usize> {
    (0..ISLAND_W as usize)
        .filter(|&x| {
            (0..ISLAND_H as usize).any(|y| {
                let pixel = buffer[y * ISLAND_W as usize + x];
                pixel.r.abs_diff(colour.0) <= tolerance
                    && pixel.g.abs_diff(colour.1) <= tolerance
                    && pixel.b.abs_diff(colour.2) <= tolerance
            })
        })
        .collect()
}

fn ring_start_in(buffer: &[slint::Rgb8Pixel]) -> usize {
    let track = columns_with(buffer, (0x2c, 0x2c, 0x2e), 0);
    (ISLAND_W as usize / 2..)
        .find(|&start| (start..start + 12).all(|x| track.contains(&x)))
        .expect("a ring track wide enough to measure")
}

struct RingSample {
    width: usize,
    scale: f32,
    centre: (f32, f32),
    pixels: Vec<slint::Rgb8Pixel>,
}

struct RingPoint {
    radius: f32,
    angle: f32,
    x: usize,
    y: usize,
}

impl RingSample {
    fn at(&self, point: &RingPoint) -> slint::Rgb8Pixel {
        self.pixels[point.y * self.width + point.x]
    }

    fn points(&self) -> Vec<RingPoint> {
        let (cx, cy) = self.centre;
        let span = (13.0 * self.scale).ceil() as i32;
        let (x0, y0) = (cx.floor() as i32 - span, cy.floor() as i32 - span);
        let mut points = Vec::new();
        for y in y0..y0 + 2 * span {
            for x in x0..x0 + 2 * span {
                let dx = (x as f32 + 0.5 - cx) / self.scale;
                let dy = (y as f32 + 0.5 - cy) / self.scale;
                points.push(RingPoint {
                    radius: (dx * dx + dy * dy).sqrt(),
                    angle: dx.atan2(-dy).to_degrees().rem_euclid(360.0),
                    x: x as usize,
                    y: y as usize,
                });
            }
        }
        points
    }

    fn box_pixels(&self) -> Vec<slint::Rgb8Pixel> {
        self.points().iter().map(|point| self.at(point)).collect()
    }
}

fn render_ring(island: &IslandWindow, view: &CollapsedView, scale: f32) -> RingSample {
    let width = (ISLAND_W as f32 * scale).ceil() as u32;
    let height = (ISLAND_H as f32 * scale).ceil() as u32;
    let pixels = crate::test_platform::render_last_window_to_buffer(width, height);
    let size = if view.has_inner { 22.0 } else { 18.0 };
    let centre = (
        (island.get_island_x() + island.get_island_width() - 10.0 - size / 2.0) * scale,
        (island.get_island_y() + island.get_island_height() / 2.0) * scale,
    );
    RingSample {
        width: width as usize,
        scale,
        centre,
        pixels,
    }
}

fn draw_ring(
    island: &IslandWindow,
    view: &CollapsedView,
    scale: f32,
    outer: Option<f32>,
    inner: Option<f32>,
    tone: i32,
    refreshing: bool,
) -> RingSample {
    island
        .window()
        .dispatch_event(WindowEvent::ScaleFactorChanged {
            scale_factor: scale,
        });
    show_collapsed(island, view);
    island.set_ring_known(outer.is_some());
    island.set_ring_left(outer.unwrap_or(0.0));
    island.set_ring_inner_known(inner.is_some());
    island.set_ring_inner_left(inner.unwrap_or(0.0));
    island.set_ring_tone(tone);
    island.set_ring_inner_tone(tone);
    island.set_ring_refreshing(refreshing);
    render_ring(island, view, scale)
}

fn ring_sample(island: &IslandWindow, view: &CollapsedView, scale: f32, tone: i32) -> RingSample {
    island
        .window()
        .dispatch_event(WindowEvent::ScaleFactorChanged {
            scale_factor: scale,
        });
    show_collapsed(island, view);
    island.set_ring_tone(tone);
    island.set_ring_inner_tone(tone);
    island.set_ring_refreshing(false);
    render_ring(island, view, scale)
}

fn ring_box_pixels(
    island: &IslandWindow,
    view: &CollapsedView,
    scale: f32,
    outer: Option<f32>,
    inner: Option<f32>,
) -> Vec<slint::Rgb8Pixel> {
    draw_ring(island, view, scale, outer, inner, 0, false).box_pixels()
}

fn arc_cover(arc: &RingSample, track: &RingSample, point: &RingPoint, ink_red: u8) -> f32 {
    let base = f32::from(track.at(point).r);
    ((f32::from(arc.at(point).r) - base) / (f32::from(ink_red) - base)).clamp(0.0, 1.0)
}

fn track_cover(track: &RingSample, point: &RingPoint) -> f32 {
    (f32::from(track.at(point).r) / TRACK_R).min(1.0)
}

fn arc_fit(arc: &RingSample, track: &RingSample, band: (f32, f32), ink_red: u8) -> (usize, usize) {
    let (mut overflow, mut uncovered) = (0, 0);
    for point in arc.points() {
        if point.radius < band.0 - 1.0 || point.radius >= band.1 + 1.0 {
            continue;
        }
        if point.angle <= 105.0 || point.angle >= 345.0 {
            continue;
        }
        let a = arc_cover(arc, track, &point, ink_red);
        let t = track_cover(track, &point);
        if a > 0.1 && t < 0.02 {
            overflow += 1;
        }
        if point.radius >= band.0 && point.radius < band.1 && t > 0.98 && a < 0.9 {
            uncovered += 1;
        }
    }
    (overflow, uncovered)
}

fn idle_view(mode: LimitRingMode, rings: LimitRings) -> CollapsedView {
    collapsed_view(
        &snapshot(Collapsed::Idle { usd: Some(1.0) }, rings),
        mode,
        OuterRing::FiveHour,
        false,
        IslandSpeedMode::Throughput,
        TimeMark::On,
    )
}

#[test]
fn arcs_stay_on_their_tracks_at_every_window_scale() {
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let mut report = Vec::new();
    for scale in [1.0f32, 1.25, 1.5] {
        let both_tracks = ring_sample(
            &island,
            &idle_view(LimitRingMode::Both, LimitRings::default()),
            scale,
            0,
        );
        let both_arcs = ring_sample(
            &island,
            &idle_view(LimitRingMode::Both, limits_of(Some(25.0), Some(25.0))),
            scale,
            2,
        );
        let single_tracks = ring_sample(
            &island,
            &idle_view(LimitRingMode::Fuller, LimitRings::default()),
            scale,
            0,
        );
        let single_arc = ring_sample(
            &island,
            &idle_view(LimitRingMode::Fuller, limits_of(Some(25.0), None)),
            scale,
            2,
        );
        for (label, arc, track, band, ink_red) in [
            ("outer", &both_arcs, &both_tracks, (8.0, 11.0), 255),
            ("inner", &both_arcs, &both_tracks, (4.0, 7.0), 173),
            ("single", &single_arc, &single_tracks, (6.0, 9.0), 255),
        ] {
            let (overflow, uncovered) = arc_fit(arc, track, band, ink_red);
            report.push((scale, label, overflow, uncovered));
        }
    }
    assert!(
        report
            .iter()
            .all(|(_, _, overflow, uncovered)| *overflow <= OVERFLOW_LIMIT
                && *uncovered <= UNCOVERED_LIMIT),
        "arcs left their tracks (scale, ring, overflow, uncovered): {report:?}"
    );
}

#[test]
fn a_ring_past_its_threshold_draws_exactly_like_a_full_ring() {
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let both = idle_view(LimitRingMode::Both, LimitRings::default());
    let single = idle_view(LimitRingMode::Fuller, LimitRings::default());
    let mut mismatched = Vec::new();
    for scale in [1.0f32, 1.25, 1.5] {
        for (label, outer, inner) in [
            ("outer", Some(95.0f32), None),
            ("inner", None, Some(91.4f32)),
        ] {
            let near = ring_box_pixels(&island, &both, scale, outer, inner);
            let full = ring_box_pixels(
                &island,
                &both,
                scale,
                outer.map(|_| 100.0),
                inner.map(|_| 100.0),
            );
            if near != full {
                let diffs = near.iter().zip(&full).filter(|(a, b)| a != b).count();
                mismatched.push(format!("{label} at {scale}: {diffs} differing pixels"));
            }
        }
        let near = ring_box_pixels(&island, &single, scale, Some(93.7), None);
        let full = ring_box_pixels(&island, &single, scale, Some(100.0), None);
        if near != full {
            mismatched.push(format!("single at {scale}"));
        }
    }
    assert!(
        mismatched.is_empty(),
        "near-full rings unlike full ones: {mismatched:?}"
    );
}

#[test]
fn a_full_outer_ring_never_covers_the_spinner() {
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let sample = draw_ring(
        &island,
        &idle_view(LimitRingMode::Both, LimitRings::default()),
        1.0,
        Some(100.0),
        None,
        2,
        true,
    );
    let red = sample
        .points()
        .iter()
        .filter(|point| point.radius >= 8.0 && point.radius < 11.0)
        .filter(|point| {
            let pixel = sample.at(point);
            pixel.r > 200 && pixel.g < 120
        })
        .count();
    assert_eq!(red, 0, "the full ring was drawn over the spinner");
}

#[test]
fn an_empty_speed_block_leaves_no_gap_before_the_ring() {
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    island.set_running_presence(1.0);
    let snapshot = snapshot(
        running(vec![Provider::Claude], 2.0, 3),
        LimitRings::default(),
    );
    for show_speed in [true, false] {
        show_collapsed(
            &island,
            &collapsed_view(
                &snapshot,
                LimitRingMode::Both,
                OuterRing::FiveHour,
                show_speed,
                IslandSpeedMode::Throughput,
                TimeMark::On,
            ),
        );
        let buffer = crate::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
        let ring_start = ring_start_in(&buffer);
        let text_end = columns_with(&buffer, (0x98, 0x98, 0x9f), 12)
            .into_iter()
            .filter(|&x| x < ring_start)
            .max()
            .unwrap_or_default();
        let gap = ring_start - text_end;
        assert!(
            gap <= MAX_EMPTY_SPEED_GAP,
            "an empty speed block left a {gap}px gap before the ring with show_speed {show_speed}"
        );
    }
}

#[test]
fn speed_that_rounds_up_to_a_thousand_is_written_in_k() {
    let shown: Vec<String> = [999.4, 999.5, 999.6]
        .into_iter()
        .map(speed_amount)
        .collect();
    assert_eq!(shown, ["999 t/s", "1.0k t/s", "1.0k t/s"].map(String::from));
}

#[test]
fn provider_key_names_claude() {
    assert_eq!(Provider::Claude.key(), "claude");
}

fn utc(instant: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(instant)
        .expect("valid timestamp")
        .with_timezone(&Utc)
}

fn session_row(
    name: &str,
    model: &str,
    cost_usd: f64,
    running_since: Option<DateTime<Utc>>,
    last_activity: Option<DateTime<Utc>>,
) -> SessionRow {
    SessionRow {
        model: model.to_string(),
        cost_usd,
        running_since,
        last_activity,
        ..SessionRow::new(Provider::Claude, name)
    }
}

fn child_row(
    name: &str,
    cost_usd: f64,
    running_since: Option<&str>,
    last_activity: &str,
) -> SessionRow {
    SessionRow {
        provider: Provider::OpenCode,
        ..session_row(
            name,
            "qwen3.8-flash-next",
            cost_usd,
            running_since.map(utc),
            Some(utc(last_activity)),
        )
    }
}

fn limit_bar(
    kind: LimitKind,
    remaining_percent: f64,
    time_left_percent: f64,
    resets_at: &str,
) -> LimitBar {
    LimitBar {
        kind,
        remaining_percent,
        time_left_percent,
        verdict: PaceVerdict::OnTrack,
        resets_at: Some(utc(resets_at)),
    }
}

fn expanded(rows: Vec<SessionRow>, bars: Vec<LimitBar>) -> ExpandedView {
    let snapshot = IslandSnapshot {
        rows,
        limit_groups: limit_bars::claude_groups(bars),
        ..snapshot(Collapsed::Idle { usd: Some(0.0) }, LimitRings::default())
    };
    expanded_view(
        &snapshot,
        utc("2026-11-25T06:20:00Z"),
        ShareRings::Money,
        SharePeriod::Week,
        true,
    )
}

#[test]
fn a_turn_at_or_before_now_shows_zeroed_minutes_and_seconds() {
    assert_eq!(format_turn(TimeDelta::seconds(-5)), "00:00");
    assert_eq!(format_turn(TimeDelta::zero()), "00:00");
}

#[test]
fn a_turn_under_an_hour_shows_padded_minutes_and_seconds() {
    assert_eq!(format_turn(TimeDelta::seconds(59)), "00:59");
    assert_eq!(format_turn(TimeDelta::seconds(61)), "01:01");
    let almost = TimeDelta::minutes(59) + TimeDelta::seconds(59);
    assert_eq!(format_turn(almost), "59:59");
}

#[test]
fn a_turn_from_an_hour_shows_hours_without_padding() {
    assert_eq!(format_turn(TimeDelta::hours(1)), "1:00:00");
    let offset = TimeDelta::hours(1) + TimeDelta::minutes(2) + TimeDelta::seconds(3);
    assert_eq!(format_turn(offset), "1:02:03");
    let long = TimeDelta::hours(12) + TimeDelta::seconds(5);
    assert_eq!(format_turn(long), "12:00:05");
}

#[test]
fn a_reset_at_or_before_now_shows_now() {
    assert_eq!(format_reset(TimeDelta::seconds(-1)), "now");
    assert_eq!(format_reset(TimeDelta::zero()), "now");
}

#[test]
fn minutes_left_round_up_to_the_whole_minute() {
    assert_eq!(format_reset(TimeDelta::seconds(30)), "1m");
    assert_eq!(format_reset(TimeDelta::seconds(60)), "1m");
    assert_eq!(format_reset(TimeDelta::seconds(61)), "2m");
    let almost = TimeDelta::minutes(59) + TimeDelta::seconds(59);
    assert_eq!(format_reset(almost), "60m");
}

#[test]
fn under_a_second_left_is_still_one_started_minute() {
    assert_eq!(format_reset(TimeDelta::milliseconds(500)), "1m");
}

#[test]
fn hours_left_show_minutes_rounded_down() {
    assert_eq!(format_reset(TimeDelta::hours(1)), "1h 0m");
    let offset = TimeDelta::hours(2) + TimeDelta::minutes(45) + TimeDelta::seconds(30);
    assert_eq!(format_reset(offset), "2h 45m");
    let almost = TimeDelta::hours(23) + TimeDelta::minutes(59) + TimeDelta::seconds(59);
    assert_eq!(format_reset(almost), "23h 59m");
}

#[test]
fn a_day_or_more_shows_days_and_hours_rounded_down() {
    assert_eq!(format_reset(TimeDelta::hours(24)), "1d 0h");
    let long = TimeDelta::days(4) + TimeDelta::hours(18) + TimeDelta::minutes(59);
    assert_eq!(format_reset(long), "4d 18h");
}

#[test]
fn limit_labels_name_the_windows_short() {
    assert_eq!(limit_label(&LimitKind::FiveHour), "5h");
    assert_eq!(limit_label(&LimitKind::SevenDay), "7d");
    assert_eq!(
        limit_label(&LimitKind::SevenDayModel("opus".to_string())),
        "7d"
    );
}

#[test]
fn a_running_row_shows_name_model_dollars_and_the_turn_timer() {
    let running = session_row(
        "magic-island",
        "opus",
        29.994,
        Some(utc("2026-11-25T06:16:19Z")),
        Some(utc("2026-11-25T06:19:58Z")),
    );
    assert_eq!(
        expanded(vec![running], Vec::new()).rows,
        vec![RowView {
            id: "magic-island".into(),
            name: "magic-island".into(),
            model: "opus".into(),
            cost: "$29.99".into(),
            speed: "".into(),
            timer: "03:41".into(),
            running: true,
            provider: "claude".into(),
            sub: false,
            ..Default::default()
        }]
    );
}

#[test]
fn a_row_that_stopped_earlier_shows_no_timer_and_no_running_mark() {
    let idle = session_row(
        "old",
        "sonnet",
        1.0,
        None,
        Some(utc("2026-11-25T05:00:00Z")),
    );
    assert_eq!(
        expanded(vec![idle], Vec::new()).rows,
        vec![RowView {
            id: "old".into(),
            name: "old".into(),
            model: "sonnet".into(),
            cost: "$1.00".into(),
            speed: "".into(),
            timer: "".into(),
            running: false,
            provider: "claude".into(),
            sub: false,
            ..Default::default()
        }]
    );
}

#[test]
fn a_row_view_carries_the_provider_key_of_its_session() {
    let mut opencode = session_row(
        "oc",
        "qwen3.8-flash-next",
        1.0,
        None,
        Some(utc("2026-11-25T05:00:00Z")),
    );
    opencode.provider = Provider::OpenCode;
    let rows = expanded(vec![opencode], Vec::new()).rows;
    assert_eq!(rows[0].provider, "opencode");
    let claude = session_row("cl", "opus", 1.0, None, Some(utc("2026-11-25T05:00:00Z")));
    let rows = expanded(vec![claude], Vec::new()).rows;
    assert_eq!(rows[0].provider, "claude");
}

#[test]
fn a_row_with_running_children_emits_sub_rows_after_it() {
    let mut thread = session_row(
        "thread",
        "opus",
        5.0,
        Some(utc("2026-11-25T06:16:19Z")),
        Some(utc("2026-11-25T06:19:58Z")),
    );
    thread.children = vec![
        child_row(
            "qwen one",
            2.0,
            Some("2026-11-25T06:18:19Z"),
            "2026-11-25T06:19:00Z",
        ),
        child_row(
            "qwen two",
            1.0,
            Some("2026-11-25T06:19:19Z"),
            "2026-11-25T06:19:58Z",
        ),
    ];
    assert_eq!(
        expanded(vec![thread], Vec::new()).rows,
        vec![
            RowView {
                id: "thread".into(),
                name: "thread".into(),
                model: "opus".into(),
                cost: "$5.00".into(),
                speed: "".into(),
                timer: "03:41".into(),
                running: true,
                provider: "claude".into(),
                sub: false,
                ..Default::default()
            },
            RowView {
                id: "qwen one".into(),
                name: "qwen one".into(),
                model: "qwen3.8-flash-next".into(),
                cost: "$2.00".into(),
                speed: "".into(),
                timer: "01:41".into(),
                running: true,
                provider: "opencode".into(),
                sub: true,
                ..Default::default()
            },
            RowView {
                id: "qwen two".into(),
                name: "qwen two".into(),
                model: "qwen3.8-flash-next".into(),
                cost: "$1.00".into(),
                speed: "".into(),
                timer: "00:41".into(),
                running: true,
                provider: "opencode".into(),
                sub: true,
                ..Default::default()
            },
        ]
    );
}

#[test]
fn only_the_first_three_children_get_a_sub_row() {
    let mut thread = session_row(
        "thread",
        "opus",
        5.0,
        Some(utc("2026-11-25T06:16:19Z")),
        Some(utc("2026-11-25T06:19:58Z")),
    );
    thread.children = (0..4)
        .map(|n| {
            child_row(
                &format!("c{n}"),
                1.0,
                (n != 1).then_some("2026-11-25T06:19:19Z"),
                "2026-11-25T06:19:58Z",
            )
        })
        .collect();
    let rows = expanded(vec![thread], Vec::new()).rows;
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].name, "thread");
    assert!(!rows[0].sub);
    assert_eq!(
        rows[1..]
            .iter()
            .map(|view| view.name.to_string())
            .collect::<Vec<String>>(),
        vec!["c0".to_string(), "c1".to_string(), "c2".to_string()]
    );
    assert!(rows[1..].iter().all(|view| view.sub));
    assert_eq!(rows[2].timer, "");
    assert!(rows[2].running, "a sub row is always shown running");
}

#[test]
fn a_row_without_children_emits_one_view_that_is_not_a_sub_row() {
    let rows = expanded(vec![running_row("thread")], Vec::new()).rows;
    assert_eq!(rows.len(), 1);
    assert!(!rows[0].sub);
}

#[test]
fn a_row_without_speed_keeps_its_cost_in_the_cost_column_when_another_row_has_a_speed() {
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    island.set_expansion(1.0);
    let mut fast = running_row("fast");
    fast.tokens_per_second = Some(131.0);
    let mut quiet = running_row("quiet");
    quiet.cost_usd = 0.17;
    let view = expanded(vec![fast, quiet], Vec::new());
    assert_eq!(view.rows[1].speed, "");
    show_expanded(&island, &view);
    assert!(island.get_rows_speed_column());
    let buffer = crate::test_platform::render_last_window_to_buffer(640, 200);
    let content_right = island.get_island_x() + island.get_island_width() - 14.0;
    let band_left = (content_right - 48.0) as usize;
    let band_right = content_right as usize;
    let ink = (81..99)
        .flat_map(|y| (band_left..band_right).map(move |x| (x, y)))
        .filter(|(x, y)| {
            let pixel = buffer[y * 640 + x];
            pixel.r > 0x60 && pixel.r.abs_diff(pixel.g) < 24 && pixel.g.abs_diff(pixel.b) < 24
        })
        .count();
    assert_eq!(
        ink, 0,
        "the second row has no speed, yet something is drawn in the speed column \
         [{band_left}, {band_right}): its cost slid right out of the cost column"
    );
}

#[test]
fn a_running_row_draws_its_speed_inside_the_panel_next_to_a_long_elided_name() {
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    island.set_expansion(1.0);
    let mut row = running_row(
        "magic-island-a-project-name-long-enough-that-it-can-only-fit-by-its-elided-head",
    );
    row.model = "claude-opus-5-5".to_string();
    row.cost_usd = 1234.567;
    row.tokens_per_second = Some(98.4);
    let view = expanded(vec![row], Vec::new());
    assert_eq!(view.rows[0].speed, "98 t/s");
    show_expanded(&island, &view);
    let buffer = crate::test_platform::render_last_window_to_buffer(640, 200);
    let content_right = island.get_island_x() + island.get_island_width() - 14.0;
    let band_left = (content_right - 52.0) as usize;
    let band_right = content_right as usize;
    let ink = (51..75)
        .flat_map(|y| (band_left..band_right).map(move |x| (x, y)))
        .filter(|(x, y)| {
            let pixel = buffer[y * 640 + x];
            (0x80..0xc8).contains(&pixel.r)
                && pixel.r.abs_diff(pixel.g) < 20
                && pixel.g.abs_diff(pixel.b) < 20
        })
        .count();
    assert!(
        ink >= 8,
        "the speed column of the row drew no secondary ink in [{band_left}, {band_right}): \
         the row overflowed the {room}px panel or the speed is missing",
        room = island.get_island_width() - 28.0,
    );
}

fn bar_marker_rows_showing_fill(time_left: f64) -> usize {
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    island.set_expansion(1.0);
    let view = expanded(
        Vec::new(),
        vec![limit_bar(
            LimitKind::FiveHour,
            96.0,
            time_left,
            "2026-11-25T09:05:00Z",
        )],
    );
    show_expanded(&island, &view);
    let buffer = crate::test_platform::render_last_window_to_buffer(640, 200);
    let fill =
        |pixel: &slint::Rgb8Pixel| pixel.r < 90 && pixel.g > 150 && pixel.g < 230 && pixel.b < 120;
    let rows: Vec<usize> = (0..200)
        .filter(|y| (0..640).filter(|x| fill(&buffer[y * 640 + x])).count() > 100)
        .collect();
    let (top, bottom) = (rows[0], rows[rows.len() - 1]);
    let dark = |pixel: &slint::Rgb8Pixel| pixel.r.max(pixel.g).max(pixel.b) < 40;
    let border = (1..639)
        .find(|x| {
            dark(&buffer[(top + 1) * 640 + x])
                && fill(&buffer[(top + 1) * 640 + x - 1])
                && dark(&buffer[(bottom - 1) * 640 + x])
        })
        .expect("the time marker's dark edge on the bar");
    (top + 1..bottom)
        .filter(|y| fill(&buffer[y * 640 + border]))
        .count()
}

#[test]
fn the_bar_marker_runs_the_full_height_of_the_bar_even_under_the_text() {
    for (time_left, place) in [
        (92.0, "under the '96% left' text"),
        (50.0, "away from the text"),
        (9.0, "under the '5h' label"),
    ] {
        assert_eq!(
            bar_marker_rows_showing_fill(time_left),
            0,
            "the marker {place} must cover the fill from top to bottom"
        );
    }
}

#[test]
fn the_bar_label_has_a_dark_outline_against_the_fill() {
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    island.set_expansion(1.0);
    let view = expanded(
        Vec::new(),
        vec![limit_bar(
            LimitKind::FiveHour,
            96.0,
            50.0,
            "2026-11-25T09:05:00Z",
        )],
    );
    show_expanded(&island, &view);
    let buffer = crate::test_platform::render_last_window_to_buffer(640, 200);
    let fill =
        |pixel: &slint::Rgb8Pixel| pixel.r < 90 && pixel.g > 150 && pixel.g < 230 && pixel.b < 120;
    let white = |pixel: &slint::Rgb8Pixel| pixel.r.min(pixel.g).min(pixel.b) > 230;
    let rows: Vec<usize> = (0..200)
        .filter(|y| (0..640).filter(|x| fill(&buffer[y * 640 + x])).count() > 100)
        .collect();
    let row = &buffer[((rows[0] + rows[rows.len() - 1]) / 2) * 640..][..640];
    let bar_left = (0..640)
        .find(|&x| fill(&row[x]))
        .expect("the fill in the middle row");
    let glyph_left = (bar_left..640)
        .find(|&x| white(&row[x]))
        .expect("the 'C' of the label");
    let darkest_left_of_glyph = row[glyph_left - 2..glyph_left]
        .iter()
        .map(|pixel| pixel.r.max(pixel.g).max(pixel.b))
        .min()
        .expect("two pixels left of the glyph");
    assert!(
        darkest_left_of_glyph < 110,
        "the label edge meets the fill without a dark outline: the darkest pixel beside it peaks at {darkest_left_of_glyph}"
    );
}

fn island_bar_orange_pixels(time_left: f64) -> usize {
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    island.set_expansion(1.0);
    let view = expanded(
        Vec::new(),
        vec![limit_bar(
            LimitKind::FiveHour,
            40.0,
            time_left,
            "2026-11-25T09:05:00Z",
        )],
    );
    show_expanded(&island, &view);
    let buffer = crate::test_platform::render_last_window_to_buffer(640, 200);
    let orange = |pixel: &slint::Rgb8Pixel| {
        pixel.r.abs_diff(0xFF) <= 8 && pixel.g.abs_diff(0x9F) <= 8 && pixel.b.abs_diff(0x0A) <= 8
    };
    buffer.iter().filter(|pixel| orange(pixel)).count()
}

#[test]
fn the_island_bar_hatches_the_overrun_in_its_own_colour() {
    let barely_behind = island_bar_orange_pixels(41.0);
    let far_behind = island_bar_orange_pixels(90.0);
    assert!(
        barely_behind > 100,
        "the over-pace 5 h fill is not orange: {barely_behind} orange pixels"
    );
    assert!(
        far_behind > barely_behind + 50,
        "the overrun from 40 % to 90 % shows no orange stripes: {far_behind} against {barely_behind}"
    );
}

#[test]
fn the_island_week_bar_paints_a_custom_over_pace_colour_in_its_deep_shade() {
    use magic_island_core::color::Rgb;
    use magic_island_core::settings::{
        DEFAULT_LIMIT_COLORS, LimitColors, RingStyle, limit_palette,
    };
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let custom = LimitColors {
        over_pace: Rgb::from_hex("#0A84FF").expect("a valid hex"),
        ..DEFAULT_LIMIT_COLORS
    };
    crate::ring_palette::apply(&island, &limit_palette(RingStyle::Custom, Some(&custom)));
    island.set_expansion(1.0);
    let view = expanded(
        Vec::new(),
        vec![limit_bar(
            LimitKind::SevenDay,
            40.0,
            90.0,
            "2026-11-29T09:05:00Z",
        )],
    );
    show_expanded(&island, &view);
    let buffer = crate::test_platform::render_last_window_to_buffer(640, 200);
    let deep_blue = buffer
        .iter()
        .filter(|pixel| {
            pixel.r.abs_diff(0x07) <= 8
                && pixel.g.abs_diff(0x5A) <= 8
                && pixel.b.abs_diff(0xAD) <= 8
        })
        .count();
    assert!(
        deep_blue > 100,
        "the over-pace week bar is not the custom blue in its deep shade: {deep_blue} pixels"
    );
}

#[derive(Debug, PartialEq)]
struct MarkerRuns {
    left_border: usize,
    core: usize,
    right_border: usize,
}

fn bar_marker_runs(scale: f32, time_left: f64) -> MarkerRuns {
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    island
        .window()
        .dispatch_event(WindowEvent::ScaleFactorChanged {
            scale_factor: scale,
        });
    island.set_expansion(1.0);
    let view = expanded(
        Vec::new(),
        vec![limit_bar(
            LimitKind::FiveHour,
            96.0,
            time_left,
            "2026-11-25T09:05:00Z",
        )],
    );
    show_expanded(&island, &view);
    let (width, height) = ((640.0 * scale) as usize, (200.0 * scale) as usize);
    let buffer = crate::test_platform::render_last_window_to_buffer(width as u32, height as u32);
    let fill =
        |pixel: &slint::Rgb8Pixel| pixel.r < 90 && pixel.g > 150 && pixel.g < 230 && pixel.b < 120;
    let white = |pixel: &slint::Rgb8Pixel| pixel.r.min(pixel.g).min(pixel.b) > 230;
    let dark = |pixel: &slint::Rgb8Pixel| pixel.r.max(pixel.g).max(pixel.b) < 25;
    let top = (0..height)
        .find(|y| (0..width).filter(|x| fill(&buffer[y * width + x])).count() > 100)
        .expect("the green fill of the bar");
    let row = &buffer[(top + 1) * width..][..width];
    let first_white = (1..width)
        .find(|&x| white(&row[x]) && !fill(&row[x - 1]))
        .expect("the white core of the marker");
    let left_border = row[..first_white]
        .iter()
        .rev()
        .take_while(|pixel| dark(pixel))
        .count();
    let core = row[first_white..]
        .iter()
        .take_while(|pixel| white(pixel))
        .count();
    let right_border = row[first_white + core..]
        .iter()
        .take_while(|pixel| dark(pixel))
        .count();
    MarkerRuns {
        left_border,
        core,
        right_border,
    }
}

#[test]
fn the_bar_marker_has_a_one_pixel_border_on_both_sides_at_every_scale() {
    for (scale, core) in [(1.0, 2), (1.25, 3), (1.5, 3), (1.75, 4), (2.0, 4)] {
        for time_left in [3.0, 6.0, 17.0, 30.0, 55.0, 81.0] {
            assert_eq!(
                bar_marker_runs(scale, time_left),
                MarkerRuns {
                    left_border: 1,
                    core,
                    right_border: 1,
                },
                "the marker at {time_left} % on a {scale}x display"
            );
        }
    }
}

#[test]
fn the_today_and_week_totals_are_formatted_as_dollars() {
    let mut snapshot = snapshot(Collapsed::Idle { usd: Some(34.0) }, LimitRings::default());
    snapshot.today_usd = 34.0;
    snapshot.week_usd = 219.53;
    let view = expanded_view(
        &snapshot,
        utc("2026-11-25T06:20:00Z"),
        ShareRings::Money,
        SharePeriod::Week,
        true,
    );
    assert_eq!(view.today, "$34.00");
    assert_eq!(view.week, "$219.53");
}

#[test]
fn the_footer_carries_three_totals_and_a_dash_while_the_month_is_unknown() {
    let mut snapshot = snapshot(Collapsed::Idle { usd: Some(34.0) }, LimitRings::default());
    snapshot.today_usd = 34.0;
    snapshot.week_usd = 219.53;
    let unknown = expanded_view(
        &snapshot,
        utc("2026-11-25T06:20:00Z"),
        ShareRings::Money,
        SharePeriod::Week,
        true,
    );
    assert_eq!(unknown.today, "$34.00");
    assert_eq!(unknown.week, "$219.53");
    assert_eq!(unknown.month, "—");
    snapshot.month_usd = Some(12345.674);
    let known = expanded_view(
        &snapshot,
        utc("2026-11-25T06:20:00Z"),
        ShareRings::Money,
        SharePeriod::Week,
        true,
    );
    assert_eq!(known.month, "$12345.67");
}

fn snapshot_with_rows(rows: Vec<SessionRow>) -> IslandSnapshot {
    let mut snapshot = snapshot(Collapsed::Idle { usd: Some(0.0) }, LimitRings::default());
    snapshot.rows = rows;
    snapshot
}

fn running_row(name: &str) -> SessionRow {
    session_row(
        name,
        "opus",
        1.0,
        Some(utc("2026-11-25T06:16:19Z")),
        Some(utc("2026-11-25T06:19:58Z")),
    )
}

fn idle_row(name: &str) -> SessionRow {
    session_row(name, "sonnet", 1.0, None, Some(utc("2026-11-25T05:00:00Z")))
}

#[test]
fn an_expanded_island_with_a_running_row_needs_a_tick() {
    let snapshot = snapshot_with_rows(vec![running_row("magic-island")]);
    assert!(needs_turn_tick(Side::Expanded, &snapshot));
}

#[test]
fn an_expanded_island_mixing_running_and_idle_rows_needs_a_tick() {
    let snapshot = snapshot_with_rows(vec![idle_row("old"), running_row("live")]);
    assert!(needs_turn_tick(Side::Expanded, &snapshot));
}

#[test]
fn an_expanded_island_without_running_rows_needs_no_tick() {
    let snapshot = snapshot_with_rows(vec![idle_row("old"), idle_row("older")]);
    assert!(!needs_turn_tick(Side::Expanded, &snapshot));
}

#[test]
fn an_expanded_island_without_rows_needs_no_tick() {
    let snapshot = snapshot_with_rows(Vec::new());
    assert!(!needs_turn_tick(Side::Expanded, &snapshot));
}

#[test]
fn a_collapsed_island_with_a_running_row_needs_no_tick() {
    let snapshot = snapshot_with_rows(vec![running_row("magic-island")]);
    assert!(!needs_turn_tick(Side::Collapsed, &snapshot));
}

fn share_list(entries: &[(&str, f64)]) -> Vec<Share> {
    entries
        .iter()
        .map(|(label, usd)| Share {
            label: (*label).to_string(),
            usd: *usd,
            tokens: 0,
        })
        .collect()
}

fn token_share_list(entries: &[(&str, u64)]) -> Vec<Share> {
    entries
        .iter()
        .map(|(label, tokens)| Share {
            label: (*label).to_string(),
            usd: 0.0,
            tokens: *tokens,
        })
        .collect()
}

fn ring_snapshot(models: &[(&str, f64)], agents: &[(&str, f64)]) -> IslandSnapshot {
    let mut snapshot = snapshot(Collapsed::Idle { usd: Some(0.0) }, LimitRings::default());
    snapshot.week_models = share_list(models);
    snapshot.week_agents = share_list(agents);
    snapshot
}

fn token_snapshot(models: &[(&str, u64)], agents: &[(&str, u64)]) -> IslandSnapshot {
    let mut snapshot = snapshot(Collapsed::Idle { usd: Some(0.0) }, LimitRings::default());
    snapshot.week_models = token_share_list(models);
    snapshot.week_agents = token_share_list(agents);
    snapshot
}

fn month_snapshot(models: &[(&str, f64)], agents: &[(&str, f64)]) -> IslandSnapshot {
    let mut snapshot = snapshot(Collapsed::Idle { usd: Some(0.0) }, LimitRings::default());
    snapshot.month_usd = Some(models.iter().map(|(_, usd)| *usd).sum());
    snapshot.month_models = share_list(models);
    snapshot.month_agents = share_list(agents);
    snapshot
}

fn rings(snapshot: &IslandSnapshot, rings: ShareRings, period: SharePeriod) -> ExpandedView {
    expanded_view(snapshot, utc("2026-11-25T06:20:00Z"), rings, period, true)
}

#[test]
fn six_models_keep_three_entries_and_merge_the_rest_into_other() {
    let snapshot = ring_snapshot(
        &[
            ("a", 50.0),
            ("b", 20.0),
            ("c", 10.0),
            ("d", 5.0),
            ("e", 3.0),
            ("f", 2.0),
        ],
        &[("Claude", 90.0)],
    );
    let view = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
    let legend: Vec<&str> = view
        .model_legend
        .iter()
        .map(|entry| entry.label.as_str())
        .collect();
    assert_eq!(legend, ["a", "b", "c", "Other"]);
    assert_eq!(view.model_legend[3].percent, "11%");
    assert_eq!(view.model_legend[0].percent, "56%");
    assert_eq!(view.model_legend[1].percent, "22%");
    assert_eq!(view.model_slices.len(), 4);
    assert_eq!(view.model_slices[3].colour, OTHER_COLOUR);
    assert_eq!(view.model_slices[0].colour, MODEL_COLOURS[0]);
}

#[test]
fn exactly_four_models_are_all_shown_with_the_palette_in_order() {
    let snapshot = ring_snapshot(
        &[("a", 40.0), ("b", 30.0), ("c", 20.0), ("d", 10.0)],
        &[("Claude", 60.0), ("OpenCode", 40.0)],
    );
    let view = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
    assert_eq!(view.model_legend.len(), 4);
    let colours: Vec<(u8, u8, u8)> = view.model_slices.iter().map(|slice| slice.colour).collect();
    assert_eq!(colours, MODEL_COLOURS.to_vec());
    let agents: Vec<&str> = view
        .agent_legend
        .iter()
        .map(|entry| entry.label.as_str())
        .collect();
    assert_eq!(agents, ["Claude", "OpenCode"]);
    assert_eq!(view.agent_slices[0].colour, (0xe0, 0x7a, 0x4f));
    assert_eq!(view.agent_slices[1].colour, (0x0a, 0x84, 0xff));
}

#[test]
fn percents_round_and_a_share_below_one_percent_shows_below_one() {
    let snapshot = ring_snapshot(&[("third", 2.0), ("two_thirds", 1.0)], &[("Claude", 1.0)]);
    let view = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
    assert_eq!(view.model_legend[0].percent, "67%");
    assert_eq!(view.model_legend[1].percent, "33%");
    let tiny = ring_snapshot(
        &[("big", 99.95), ("small", 0.03), ("smaller", 0.02)],
        &[("Claude", 100.0)],
    );
    let view = rings(&tiny, ShareRings::Money, SharePeriod::Week);
    assert_eq!(view.model_legend[0].percent, "100%");
    assert_eq!(view.model_legend[1].percent, "<1%");
    assert_eq!(view.model_legend[2].percent, "<1%");
}

#[test]
fn a_single_share_rings_as_one_full_ring_path() {
    let snapshot = ring_snapshot(&[("opus", 5.0)], &[("Claude", 5.0)]);
    let view = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
    assert_eq!(view.model_slices.len(), 1);
    let commands = &view.model_slices[0].commands;
    assert!(commands.starts_with('M'), "{commands}");
    assert!(commands.ends_with('Z'), "{commands}");
    assert!(commands.contains("A 20 20 0 1 1 20 40"), "{commands}");
    assert!(commands.contains("A 13 13 0 1 0 20 33"), "{commands}");
    assert_eq!(view.model_legend[0].percent, "100%");
}

#[test]
fn slice_paths_open_at_twelve_oclock_and_close() {
    let snapshot = ring_snapshot(&[("big", 60.0), ("small", 40.0)], &[("Claude", 100.0)]);
    let view = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
    assert_eq!(view.model_slices.len(), 2);
    for slice in &view.model_slices {
        assert!(slice.commands.starts_with('M'), "{}", slice.commands);
        assert!(slice.commands.contains(" A "), "{}", slice.commands);
        assert!(slice.commands.ends_with('Z'), "{}", slice.commands);
    }
    assert!(
        view.model_slices[0].commands.starts_with("M 20 0 "),
        "{}",
        view.model_slices[0].commands
    );
    assert!(
        view.model_slices[0].commands.contains("A 20 20 0 1 1"),
        "216° arc"
    );
    assert!(
        view.model_slices[1].commands.contains("A 20 20 0 0 1"),
        "144° arc"
    );
}

#[test]
fn a_zero_week_hides_the_share_line() {
    let snapshot = ring_snapshot(&[], &[]);
    assert!(!rings(&snapshot, ShareRings::Money, SharePeriod::Week).shares_visible);
    assert!(!rings(&snapshot, ShareRings::Money, SharePeriod::Today).shares_visible);
}

#[test]
fn off_hides_the_line_and_today_uses_todays_lists() {
    let mut snapshot = ring_snapshot(&[("opus", 5.0)], &[("Claude", 5.0)]);
    snapshot.today_models = share_list(&[("sonnet", 1.0)]);
    snapshot.today_agents = share_list(&[("OpenCode", 1.0)]);
    assert!(!rings(&snapshot, ShareRings::Off, SharePeriod::Week).shares_visible);
    assert!(
        rings(&snapshot, ShareRings::Off, SharePeriod::Week)
            .model_slices
            .is_empty()
    );
    let week = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
    assert!(week.shares_visible);
    assert_eq!(week.model_legend[0].label, "opus");
    let today = rings(&snapshot, ShareRings::Money, SharePeriod::Today);
    assert!(today.shares_visible);
    assert_eq!(today.model_legend[0].label, "sonnet");
    assert_eq!(today.agent_legend[0].label, "OpenCode");
}

#[test]
fn month_rings_read_the_month_lists_once_the_month_is_known() {
    let snapshot = month_snapshot(
        &[("haiku", 2.0), ("opus", 1.0)],
        &[("OpenCode", 2.0), ("Claude", 1.0)],
    );
    let view = rings(&snapshot, ShareRings::Money, SharePeriod::Month);
    assert!(view.shares_visible);
    assert_eq!(view.model_legend[0].label, "haiku");
    assert_eq!(view.model_legend[1].label, "opus");
    assert_eq!(view.agent_legend[0].label, "OpenCode");
}

#[test]
fn an_unknown_month_hides_the_rings_line_even_with_lists() {
    let mut snapshot = month_snapshot(&[("opus", 5.0)], &[("Claude", 5.0)]);
    snapshot.month_usd = None;
    let view = rings(&snapshot, ShareRings::Money, SharePeriod::Month);
    assert!(!view.shares_visible, "an unknown month shows rings");
    assert!(view.model_slices.is_empty());
    assert!(view.agent_slices.is_empty());
    assert!(view.model_legend.is_empty());
}

#[test]
fn token_mode_orders_by_tokens_not_money_and_labels_compact_amounts() {
    let mut snapshot = token_snapshot(
        &[
            ("sonnet", 9_400),
            ("opus", 950),
            ("haiku", 23_000_000),
            ("big", 1_200_000_000),
        ],
        &[("Claude", 1_200_030_350)],
    );
    snapshot.week_models[0].usd = 50.0;
    snapshot.week_models[1].usd = 40.0;
    let view = rings(&snapshot, ShareRings::Tokens, SharePeriod::Week);
    let legend: Vec<&str> = view
        .model_legend
        .iter()
        .map(|entry| entry.label.as_str())
        .collect();
    assert_eq!(legend, ["big", "haiku", "sonnet", "opus"]);
    let amounts: Vec<&str> = view
        .model_legend
        .iter()
        .map(|entry| entry.amount.as_str())
        .collect();
    assert_eq!(amounts, ["1.2B", "23M", "9.4k", "950"]);
    assert_eq!(view.model_legend[1].percent, "2%");
    assert_eq!(view.model_legend[0].percent, "98%");
    assert!(view.model_slices.len() >= 3, "the token slices vanished");
}

#[test]
fn token_mode_breaks_ties_by_label_and_merges_the_merged_amount_into_other() {
    let snapshot = token_snapshot(
        &[
            ("alpha", 5_000),
            ("beta", 5_000),
            ("gamma", 4_000),
            ("delta", 3_000),
            ("eps", 2_000),
        ],
        &[("Claude", 19_000)],
    );
    let view = rings(&snapshot, ShareRings::Tokens, SharePeriod::Week);
    let legend: Vec<&str> = view
        .model_legend
        .iter()
        .map(|entry| entry.label.as_str())
        .collect();
    assert_eq!(legend, ["alpha", "beta", "gamma", "Other"]);
    assert_eq!(view.model_legend[3].amount, "5.0k");
    assert_eq!(view.model_legend[0].percent, "26%");
    assert_eq!(view.model_legend[3].percent, "26%");
    assert_eq!(view.model_slices.len(), 4);
}

#[test]
fn a_lone_small_token_share_prints_the_plain_number() {
    let snapshot = token_snapshot(&[("opus", 950)], &[("Claude", 950)]);
    let view = rings(&snapshot, ShareRings::Tokens, SharePeriod::Week);
    assert_eq!(view.model_legend[0].amount, "950");
    assert_eq!(view.model_legend[0].percent, "100%");
}

#[test]
fn each_measure_hides_the_line_when_its_period_counted_nothing() {
    let money_only = ring_snapshot(&[("opus", 5.0)], &[("Claude", 5.0)]);
    assert!(rings(&money_only, ShareRings::Money, SharePeriod::Week).shares_visible);
    assert!(
        !rings(&money_only, ShareRings::Tokens, SharePeriod::Week).shares_visible,
        "token rings drew a week that counted no tokens"
    );
    let tokens_only = token_snapshot(&[("opus", 5_000)], &[("Claude", 5_000)]);
    assert!(rings(&tokens_only, ShareRings::Tokens, SharePeriod::Week).shares_visible);
    assert!(
        !rings(&tokens_only, ShareRings::Money, SharePeriod::Week).shares_visible,
        "money rings drew a week that cost no money"
    );
}

#[test]
fn the_money_legend_writes_amounts_like_the_ring_total() {
    let snapshot = ring_snapshot(
        &[("big", 1576.41), ("cents", 7.26), ("mote", 0.001)],
        &[("Claude", 1583.671)],
    );
    let view = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
    assert_eq!(view.model_legend[0].amount, "$1.6k");
    assert_eq!(view.model_legend[1].amount, "$7.3");
    assert_eq!(view.model_legend[2].amount, "<$0.1");
}

fn shares_window(models: &[(&str, f64)], agents: &[(&str, f64)]) -> IslandWindow {
    let island = crate::test_platform::island_in_bundled_font();
    island.set_expansion(1.0);
    let snapshot = month_snapshot(models, agents);
    let view = expanded_view(
        &snapshot,
        utc("2026-11-25T06:20:00Z"),
        ShareRings::Money,
        SharePeriod::Month,
        true,
    );
    show_expanded(&island, &view);
    crate::test_platform::render_last_window(640, 200);
    island
}

#[test]
fn the_two_share_pairs_split_the_panel_width_evenly() {
    let island = shares_window(
        &[
            ("opus", 1014.4),
            ("qwen3.8-flash-next", 9.51),
            ("sonnet", 3.96),
            ("haiku", 3.0),
        ],
        &[("Claude", 1021.0), ("OpenCode", 9.51)],
    );
    let models = island.get_model_pair_width();
    let agents = island.get_agent_pair_width();
    assert!(models > 0.0, "the model pair was given no width");
    assert!(agents > 0.0, "the agent pair was given no width");
    assert!(
        (models - agents).abs() < 0.01,
        "the model pair took {models}px and the agent pair {agents}px: the halves must be equal"
    );
}

#[test]
fn the_real_share_row_splits_the_panel_the_way_the_probe_measures_it() {
    let island = shares_window(&[("opus", 1014.4)], &[("Claude", 1021.0)]);
    let buffer = crate::test_platform::render_last_window_to_buffer(640, 200);
    let footer_rows_height = 16.0;
    let above_footer =
        (island.get_island_y() + island.get_expanded_height() - 4.0 * footer_rows_height) as usize;
    let mut xs: Vec<usize> = Vec::new();
    for (index, pixel) in buffer.iter().enumerate() {
        if index / 640 >= above_footer {
            continue;
        }
        let brightest = pixel
            .r
            .max(pixel.g)
            .max(pixel.b)
            .saturating_sub(pixel.r.min(pixel.g).min(pixel.b));
        if brightest > 40 {
            xs.push(index % 640);
        }
    }
    xs.sort_unstable();
    let mut clusters: Vec<Vec<usize>> = Vec::new();
    for x in xs {
        match clusters.last_mut() {
            Some(last) if x - *last.last().unwrap() <= 40 => last.push(x),
            _ => clusters.push(vec![x]),
        }
    }
    let means: Vec<f64> = clusters
        .iter()
        .map(|cluster| cluster.iter().sum::<usize>() as f64 / cluster.len() as f64)
        .collect();
    assert_eq!(
        clusters.len(),
        2,
        "the two coloured share rings did not form two clusters: {means:?} from {clusters:?}",
    );
    let expected_half = (380.0 - 2.0 * 14.0 - 12.0) / 2.0;
    let expected_distance = expected_half + 12.0;
    let distance = means[1] - means[0];
    assert!(
        (distance - expected_distance).abs() < 3.0,
        "the rings the user sees are {distance}px apart, half the panel content plus \
         the spacing is {expected_distance}px: the row in the panel and the measured \
         probe row are not the same row"
    );
}

#[test]
fn the_details_link_sits_above_the_footer_numbers() {
    let _island = shares_window(&[("opus", 1014.4)], &[("Claude", 1021.0)]);
    let buffer = crate::test_platform::render_last_window_to_buffer(640, 200);
    let rows_where = |test: &dyn Fn(&slint::Rgb8Pixel) -> bool| -> Vec<usize> {
        (0..200)
            .filter(|y| (0..640).any(|x| test(&buffer[y * 640 + x])))
            .collect()
    };
    let blue = rows_where(&|pixel| {
        pixel.b > 150
            && pixel.b.saturating_sub(pixel.r) > 90
            && pixel.b.saturating_sub(pixel.g) > 50
    });
    let white = rows_where(&|pixel| pixel.r > 220 && pixel.g > 220 && pixel.b > 220);
    let details_bottom = *blue.last().expect("the Details link is drawn");
    let lowest_text = *white.last().expect("the footer numbers are drawn");
    assert!(
        lowest_text > details_bottom,
        "the footer numbers (lowest white row {lowest_text}) must be below 'Details ›' (down to row {details_bottom})"
    );
}

#[test]
fn a_pointer_click_on_the_details_link_opens_details() {
    let island = shares_window(&[("opus", 1014.4)], &[("Claude", 1021.0)]);
    let buffer = crate::test_platform::render_last_window_to_buffer(640, 200);
    let blue: Vec<(usize, usize)> = buffer
        .iter()
        .enumerate()
        .filter(|(index, pixel)| {
            (300..520).contains(&(index % 640))
                && pixel.b > 150
                && pixel.b.saturating_sub(pixel.r) > 90
                && pixel.b.saturating_sub(pixel.g) > 50
        })
        .map(|(index, _)| (index % 640, index / 640))
        .collect();
    assert!(blue.len() >= 40, "no blue 'Details ›' link is drawn");
    let centre_x = blue.iter().map(|(x, _)| *x).sum::<usize>() as f32 / blue.len() as f32;
    let centre_y = blue.iter().map(|(_, y)| *y).sum::<usize>() as f32 / blue.len() as f32;
    let opened = Rc::new(Cell::new(0));
    let counter = Rc::clone(&opened);
    island.on_open_details(move || {
        counter.set(counter.get() + 1);
    });
    let position = slint::LogicalPosition::new(centre_x, centre_y);
    let button = slint::platform::PointerEventButton::Left;
    let window = island.window();
    window.dispatch_event(WindowEvent::PointerMoved { position });
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    window.dispatch_event(WindowEvent::PointerReleased { position, button });
    window.dispatch_event(WindowEvent::PointerExited);
    assert_eq!(
        opened.get(),
        1,
        "a click on the 'Details ›' link at ({centre_x}, {centre_y}) did not reach it"
    );
}

#[test]
fn the_refresh_link_is_drawn_left_of_the_details_link() {
    let island = shares_window(&[("opus", 1014.4)], &[("Claude", 1021.0)]);
    let buffer = crate::test_platform::render_last_window_to_buffer(640, 200);
    let blue = |x: usize, y: usize| {
        let pixel = &buffer[y * 640 + x];
        pixel.b > 150
            && pixel.b.saturating_sub(pixel.r) > 90
            && pixel.b.saturating_sub(pixel.g) > 50
    };
    let count = (40..200)
        .flat_map(|y| (100..300).map(move |x| (x, y)))
        .filter(|(x, y)| blue(*x, *y))
        .count();
    assert!(
        count >= 40,
        "the row shows no blue '↻ Refresh' link on the left ({count} blue pixels)"
    );
    assert!(
        island.get_refresh_link_x() < island.get_island_x() + 190.0,
        "the Refresh link sits in the right half at {}",
        island.get_refresh_link_x()
    );
    assert_eq!(
        island.get_refresh_cursor(),
        MouseCursorInner::BuiltIn(BuiltInMouseCursor::Pointer)
    );
}

#[test]
fn a_pointer_click_on_the_refresh_link_refreshes() {
    let island = shares_window(&[("opus", 1014.4)], &[("Claude", 1021.0)]);
    let buffer = crate::test_platform::render_last_window_to_buffer(640, 200);
    let blue: Vec<(usize, usize)> = buffer
        .iter()
        .enumerate()
        .filter(|(index, pixel)| {
            (100..300).contains(&(index % 640))
                && pixel.b > 150
                && pixel.b.saturating_sub(pixel.r) > 90
                && pixel.b.saturating_sub(pixel.g) > 50
        })
        .map(|(index, _)| (index % 640, index / 640))
        .collect();
    assert!(blue.len() >= 40, "no blue '↻ Refresh' link is drawn");
    let centre_x = blue.iter().map(|(x, _)| *x).sum::<usize>() as f32 / blue.len() as f32;
    let centre_y = blue.iter().map(|(_, y)| *y).sum::<usize>() as f32 / blue.len() as f32;
    let refreshed = Rc::new(Cell::new(0));
    let counter = Rc::clone(&refreshed);
    island.on_refresh(move || {
        counter.set(counter.get() + 1);
    });
    let position = slint::LogicalPosition::new(centre_x, centre_y);
    let button = slint::platform::PointerEventButton::Left;
    let window = island.window();
    window.dispatch_event(WindowEvent::PointerMoved { position });
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    window.dispatch_event(WindowEvent::PointerReleased { position, button });
    window.dispatch_event(WindowEvent::PointerExited);
    assert_eq!(
        refreshed.get(),
        1,
        "a click on the '↻ Refresh' link at ({centre_x}, {centre_y}) did not reach it"
    );
}

#[test]
fn the_refresh_link_fades_on_hover_and_press() {
    let island = shares_window(&[("opus", 1014.4)], &[("Claude", 1021.0)]);
    let x = island.get_refresh_link_x();
    let y = island.get_refresh_link_y();
    let width = island.get_refresh_link_width();
    let height = island.get_refresh_link_height();
    let max_blue = || -> u8 {
        let buffer = crate::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
        let x0 = x.max(0.0) as usize;
        let y0 = y.max(0.0) as usize;
        let x1 = ((x + width).min(ISLAND_W as f32 - 1.0)) as usize;
        let y1 = ((y + height).min(ISLAND_H as f32 - 1.0)) as usize;
        (y0..=y1)
            .flat_map(|row| (x0..=x1).map(move |column| (column, row)))
            .map(|(column, row)| buffer[row * ISLAND_W as usize + column].b)
            .max()
            .expect("the refresh link box holds pixels")
    };
    let centre = slint::LogicalPosition::new(x + width / 2.0, y + height / 2.0);
    let window = island.window();
    let rest = max_blue();
    assert!(
        rest > 250,
        "the refresh link does not draw full blue at rest"
    );

    window.dispatch_event(WindowEvent::PointerMoved { position: centre });
    crate::test_platform::finish_animations();
    let hovered = max_blue();
    let hover_expected = (rest as f32 * 0.8).round() as u8;
    assert!(
        hovered.abs_diff(hover_expected) <= 3,
        "hovering the refresh link left the blue channel at {hovered}, expected {hover_expected}"
    );

    window.dispatch_event(WindowEvent::PointerPressed {
        position: centre,
        button: slint::platform::PointerEventButton::Left,
    });
    crate::test_platform::finish_animations();
    let pressed = max_blue();
    let press_expected = (rest as f32 * 0.6).round() as u8;
    assert!(
        pressed.abs_diff(press_expected) <= 3,
        "pressing the refresh link left the blue channel at {pressed}, expected {press_expected}"
    );

    window.dispatch_event(WindowEvent::PointerReleased {
        position: centre,
        button: slint::platform::PointerEventButton::Left,
    });
    window.dispatch_event(WindowEvent::PointerExited);
    crate::test_platform::finish_animations();
    assert_eq!(max_blue(), rest);
}

#[test]
fn the_details_link_fades_on_hover_and_press() {
    let island = shares_window(&[("opus", 1014.4)], &[("Claude", 1021.0)]);
    let x = island.get_details_link_x();
    let y = island.get_details_link_y();
    let width = island.get_details_link_width();
    let height = island.get_details_link_height();
    let max_blue = || -> u8 {
        let buffer = crate::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
        let x0 = x.max(0.0) as usize;
        let y0 = y.max(0.0) as usize;
        let x1 = ((x + width).min(ISLAND_W as f32 - 1.0)) as usize;
        let y1 = ((y + height).min(ISLAND_H as f32 - 1.0)) as usize;
        (y0..=y1)
            .flat_map(|row| (x0..=x1).map(move |column| (column, row)))
            .map(|(column, row)| buffer[row * ISLAND_W as usize + column].b)
            .max()
            .expect("the details link box holds pixels")
    };
    let centre = slint::LogicalPosition::new(x + width / 2.0, y + height / 2.0);
    let window = island.window();
    let rest = max_blue();
    assert!(
        rest >= 240,
        "the details link does not draw its full blue at rest: {rest} at box ({x},{y},{width},{height})"
    );

    window.dispatch_event(WindowEvent::PointerMoved { position: centre });
    crate::test_platform::finish_animations();
    let hovered = max_blue();
    let hover_expected = (rest as f32 * 0.8).round() as u8;
    assert!(
        hovered.abs_diff(hover_expected) <= 3,
        "hovering the details link left the blue channel at {hovered}, expected {hover_expected}"
    );

    window.dispatch_event(WindowEvent::PointerPressed {
        position: centre,
        button: slint::platform::PointerEventButton::Left,
    });
    crate::test_platform::finish_animations();
    let pressed = max_blue();
    let press_expected = (rest as f32 * 0.6).round() as u8;
    assert!(
        pressed.abs_diff(press_expected) <= 3,
        "pressing the details link left the blue channel at {pressed}, expected {press_expected}"
    );

    window.dispatch_event(WindowEvent::PointerReleased {
        position: centre,
        button: slint::platform::PointerEventButton::Left,
    });
    window.dispatch_event(WindowEvent::PointerExited);
    crate::test_platform::finish_animations();
    assert_eq!(max_blue(), rest);
}

#[test]
fn both_legends_show_every_name_in_full_at_the_real_panel_width() {
    let island = shares_window(
        &[("opus", 1014.4), ("sonnet", 3.96), ("haiku", 3.0)],
        &[("Claude", 1021.0), ("OpenCode", 9.51)],
    );
    assert!(
        island.get_model_names_width() >= island.get_model_names_preferred() - 0.01,
        "a model name is elided: the column is {}px, the widest name needs {}px",
        island.get_model_names_width(),
        island.get_model_names_preferred(),
    );
    assert!(
        island.get_agent_names_width() >= island.get_agent_names_preferred() - 0.01,
        "an agent name is elided: the column is {}px, the widest name needs {}px",
        island.get_agent_names_width(),
        island.get_agent_names_preferred(),
    );
}

#[test]
fn a_wider_amount_elides_the_agent_name_rather_than_overflowing_the_pair() {
    let island = shares_window(
        &[("opus", 12345.4)],
        &[("Claude", 99_400.0), ("OpenCode", 0.04)],
    );
    assert!(
        island.get_agent_names_width() < island.get_agent_names_preferred(),
        "the name column was given its full {}px even though the amounts are too wide: \
         an elided name would be cut and untested",
        island.get_agent_names_preferred(),
    );
}

#[test]
fn the_amount_columns_take_no_more_room_than_their_widest_amount() {
    let island = shares_window(
        &[("opus", 1014.4), ("sonnet", 3.96), ("haiku", 3.0)],
        &[("Claude", 1021.0), ("OpenCode", 9.51)],
    );
    assert!(
        island.get_model_amounts_width() > 0.0,
        "the model amount column was given no width"
    );
    assert!(
        island.get_model_amounts_width() <= island.get_model_amounts_preferred() + 0.01,
        "the model amount column took {}px, its widest amount needs only {}px",
        island.get_model_amounts_width(),
        island.get_model_amounts_preferred(),
    );
    assert!(
        island.get_agent_amounts_width() <= island.get_agent_amounts_preferred() + 0.01,
        "the agent amount column took {}px, its widest amount needs only {}px",
        island.get_agent_amounts_width(),
        island.get_agent_amounts_preferred(),
    );
}

#[test]
fn compact_token_amounts_never_show_a_value_that_belongs_in_the_next_unit() {
    let shown: Vec<String> = [
        999_u64,
        1_000,
        9_949,
        9_950,
        9_999,
        10_000,
        999_499,
        999_500,
        999_999,
        1_000_000,
        9_999_999,
        999_999_999,
        1_000_000_000,
    ]
    .into_iter()
    .map(token_amount)
    .collect();
    assert_eq!(
        shown,
        [
            "999", "1.0k", "9.9k", "10k", "10k", "10k", "999k", "1.0M", "1.0M", "1.0M", "10M",
            "1.0B", "1.0B"
        ]
        .map(String::from)
    );
}

#[test]
fn a_model_that_cost_nothing_is_invisible_in_money_mode_and_visible_in_token_mode() {
    let paid = [("opus", 6.0), ("sonnet", 3.0), ("qwen3.8-flash-next", 0.4)];
    let mixed = {
        let mut snapshot = snapshot(Collapsed::Idle { usd: Some(0.0) }, LimitRings::default());
        snapshot.week_models = vec![
            Share {
                label: "opus".to_string(),
                usd: 6.0,
                tokens: 60_000,
            },
            Share {
                label: "sonnet".to_string(),
                usd: 3.0,
                tokens: 30_000,
            },
            Share {
                label: "qwen3.8-flash-next".to_string(),
                usd: 0.4,
                tokens: 4_000,
            },
            Share {
                label: "free".to_string(),
                usd: 0.0,
                tokens: 90_000,
            },
        ];
        snapshot.week_agents = vec![
            Share {
                label: "Claude".to_string(),
                usd: 9.4,
                tokens: 93_000,
            },
            Share {
                label: "OpenCode".to_string(),
                usd: 0.0,
                tokens: 91_000,
            },
        ];
        snapshot
    };
    let without_free = {
        let mut snapshot = snapshot(Collapsed::Idle { usd: Some(0.0) }, LimitRings::default());
        snapshot.week_models = paid
            .into_iter()
            .map(|(label, usd)| Share {
                label: label.to_string(),
                usd,
                tokens: 0,
            })
            .collect();
        snapshot.week_agents = vec![Share {
            label: "Claude".to_string(),
            usd: 9.4,
            tokens: 0,
        }];
        snapshot
    };
    let mixed_view = rings(&mixed, ShareRings::Money, SharePeriod::Week);
    let without_free_view = rings(&without_free, ShareRings::Money, SharePeriod::Week);
    assert_eq!(
        ExpandedView {
            share_legend_rows: 0,
            ..mixed_view
        },
        ExpandedView {
            share_legend_rows: 0,
            ..without_free_view
        },
        "a model that cost nothing changes what the money mode shows"
    );
    let token_view = rings(&mixed, ShareRings::Tokens, SharePeriod::Week);
    assert_eq!(token_view.model_legend.len(), 4);
    assert_eq!(token_view.model_legend[0].label, "free");
}

#[test]
fn the_off_island_is_narrower_than_the_fuller_island_by_the_ring_box_and_its_padding() {
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let snapshot = snapshot(
        Collapsed::Idle { usd: Some(0.0) },
        LimitRings {
            five_hour: Some(ring(60.0)),
            week: None,
            fuller: Some(ring(60.0)),
        },
    );
    show_collapsed(
        &island,
        &collapsed_view(
            &snapshot,
            LimitRingMode::Fuller,
            OuterRing::FiveHour,
            true,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        ),
    );
    crate::test_platform::render_last_window(640, 200);
    let with_ring = island.get_island_width();
    show_collapsed(
        &island,
        &collapsed_view(
            &snapshot,
            LimitRingMode::Off,
            OuterRing::FiveHour,
            true,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        ),
    );
    crate::test_platform::render_last_window(640, 200);
    let without_ring = island.get_island_width();
    assert_eq!(
        with_ring - without_ring,
        18.0 + 8.0,
        "the Off island must lose exactly the ring box and its left padding"
    );
}

#[test]
fn the_remaining_share_arc_is_drawn_with_round_caps() {
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    island.set_loading(false);
    island.set_running(false);
    island.set_ring_visible(true);
    island.set_ring_known(true);
    island.set_ring_left(25.0);
    island.set_ring_tone(2);
    island.set_ring_has_inner(false);
    island.set_ring_inner_known(false);
    island.set_ring_refreshing(false);
    let buffer = crate::test_platform::render_last_window_to_buffer(640, 200);
    let centre_x = island.get_island_x() + island.get_island_width() - 10.0 - 9.0;
    let centre_y = island.get_island_y() + island.get_island_height() / 2.0;
    let pixel = |x: f32, y: f32| -> slint::Rgb8Pixel {
        buffer[y.floor() as usize * 640 + x.floor() as usize]
    };
    let past_the_arc_end = pixel(centre_x + 0.5, centre_y - 7.5);
    assert!(
        u16::from(past_the_arc_end.r) > u16::from(past_the_arc_end.g) + 32,
        "no round cap sticks past the arc end at ({}, {}): {past_the_arc_end:?}",
        centre_x + 0.5,
        centre_y - 7.5,
    );
    let at_the_centre = pixel(centre_x, centre_y);
    assert!(
        !(at_the_centre.r > 0x80 && at_the_centre.g < 0x80 && at_the_centre.b < 0x80),
        "the middle of the ring is painted red, so this is not a ring: {at_the_centre:?}"
    );
}

#[test]
fn three_wide_totals_still_fit_the_footer() {
    let island = crate::test_platform::island_in_bundled_font();
    island.set_expansion(1.0);
    let snapshot = month_snapshot(&[("opus", 12345.67)], &[("Claude", 12345.67)]);
    let mut view = expanded_view(
        &snapshot,
        utc("2026-11-25T06:20:00Z"),
        ShareRings::Money,
        SharePeriod::Month,
        true,
    );
    assert_eq!(view.month, "$12345.67");
    let odometers = IslandOdometers::default();
    odometers.show_expanded(&island, &view);
    let widest = "$12,345.67".to_string();
    view.today = widest.clone();
    view.week = widest.clone();
    view.month = widest.clone();
    odometers.show_expanded(&island, &view);
    crate::test_platform::render_last_window(ISLAND_W, ISLAND_H);
    let three = island.get_footer_width();
    view.month = String::new();
    odometers.show_expanded(&island, &view);
    crate::test_platform::render_last_window(ISLAND_W, ISLAND_H);
    let without_month = island.get_footer_width();
    assert!(
        three > without_month,
        "the 30 days column takes no room: {three}px with it, {without_month}px without it"
    );
    let room = island.get_footer_room();
    assert!(
        three <= room,
        "three \"$12,345.67\" columns need {three}px, the footer has {room}px"
    );
}

#[derive(Debug)]
enum Op {
    Move(f64, f64),
    Line(f64, f64),
    Arc {
        radius: f64,
        large: bool,
        sweep: bool,
        to: (f64, f64),
    },
    Close,
}

fn parse_ops(commands: &str) -> Vec<Op> {
    let tokens: Vec<&str> = commands.split_whitespace().collect();
    let number = |index: usize| -> f64 {
        tokens[index]
            .parse()
            .unwrap_or_else(|_| panic!("bad number {:?} in {commands}", tokens[index]))
    };
    let mut ops = Vec::new();
    let mut index = 0;
    while index < tokens.len() {
        match tokens[index] {
            "M" => {
                ops.push(Op::Move(number(index + 1), number(index + 2)));
                index += 3;
            }
            "L" => {
                ops.push(Op::Line(number(index + 1), number(index + 2)));
                index += 3;
            }
            "A" => {
                assert_eq!(number(index + 1), number(index + 2), "{commands}");
                assert_eq!(number(index + 3), 0.0, "{commands}");
                ops.push(Op::Arc {
                    radius: number(index + 1),
                    large: tokens[index + 4] == "1",
                    sweep: tokens[index + 5] == "1",
                    to: (number(index + 6), number(index + 7)),
                });
                index += 8;
            }
            "Z" => {
                ops.push(Op::Close);
                index += 1;
            }
            other => panic!("unknown command {other} in {commands}"),
        }
    }
    ops
}

type Point = (f64, f64);

fn arc_points(
    from: Point,
    to: Point,
    radius: f64,
    large: bool,
    sweep: bool,
) -> Option<(Point, Vec<Point>)> {
    if from == to {
        return None;
    }
    let (x1p, y1p) = ((from.0 - to.0) / 2.0, (from.1 - to.1) / 2.0);
    let mut r = radius;
    let lambda = (x1p * x1p + y1p * y1p) / (r * r);
    if lambda > 1.0 {
        r *= lambda.sqrt();
    }
    let numerator = (r * r * r * r - r * r * y1p * y1p - r * r * x1p * x1p).max(0.0);
    let denominator = r * r * y1p * y1p + r * r * x1p * x1p;
    let sign = if large != sweep { 1.0 } else { -1.0 };
    let coef = sign * (numerator / denominator).sqrt();
    let centre = (
        coef * y1p + (from.0 + to.0) / 2.0,
        -coef * x1p + (from.1 + to.1) / 2.0,
    );
    let start = (from.1 - centre.1).atan2(from.0 - centre.0);
    let end = (to.1 - centre.1).atan2(to.0 - centre.0);
    let mut delta = end - start;
    if sweep && delta < 0.0 {
        delta += 2.0 * PI;
    }
    if !sweep && delta > 0.0 {
        delta -= 2.0 * PI;
    }
    let steps = 180;
    let points = (1..=steps)
        .map(|step| {
            let angle = start + delta * step as f64 / steps as f64;
            (centre.0 + r * angle.cos(), centre.1 + r * angle.sin())
        })
        .collect();
    Some((centre, points))
}

struct Traced {
    polygons: Vec<Vec<(f64, f64)>>,
    centres: Vec<(f64, f64)>,
    omitted_arcs: usize,
}

fn trace(commands: &str) -> Traced {
    let mut polygons: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut centres = Vec::new();
    let mut omitted_arcs = 0;
    let mut current: Vec<(f64, f64)> = Vec::new();
    for op in parse_ops(commands) {
        match op {
            Op::Move(x, y) => {
                if current.len() > 1 {
                    polygons.push(std::mem::take(&mut current));
                }
                current = vec![(x, y)];
            }
            Op::Line(x, y) => current.push((x, y)),
            Op::Arc {
                radius,
                large,
                sweep,
                to,
            } => {
                let from = *current.last().expect("arc after a point");
                match arc_points(from, to, radius, large, sweep) {
                    Some((centre, points)) => {
                        centres.push(centre);
                        current.extend(points);
                    }
                    None => {
                        omitted_arcs += 1;
                        current.push(to);
                    }
                }
            }
            Op::Close => polygons.push(std::mem::take(&mut current)),
        }
    }
    if current.len() > 1 {
        polygons.push(current);
    }
    Traced {
        polygons,
        centres,
        omitted_arcs,
    }
}

fn winding(polygons: &[Vec<(f64, f64)>], point: (f64, f64)) -> i32 {
    let mut total = 0;
    for polygon in polygons {
        for index in 0..polygon.len() {
            let a = polygon[index];
            let b = polygon[(index + 1) % polygon.len()];
            let cross = (b.0 - a.0) * (point.1 - a.1) - (point.0 - a.0) * (b.1 - a.1);
            if a.1 <= point.1 {
                if b.1 > point.1 && cross > 0.0 {
                    total += 1;
                }
            } else if b.1 <= point.1 && cross < 0.0 {
                total -= 1;
            }
        }
    }
    total
}

fn filled_area(commands: &str) -> f64 {
    let traced = trace(commands);
    let step = 0.25;
    let mut count = 0usize;
    for ix in 0..160 {
        for iy in 0..160 {
            let point = ((ix as f64 + 0.5) * step, (iy as f64 + 0.5) * step);
            if winding(&traced.polygons, point) != 0 {
                count += 1;
            }
        }
    }
    count as f64 * step * step
}

fn polygon_area(commands: &str) -> f64 {
    trace(commands)
        .polygons
        .iter()
        .map(|polygon| {
            let mut twice = 0.0;
            for index in 0..polygon.len() {
                let a = polygon[index];
                let b = polygon[(index + 1) % polygon.len()];
                twice += a.0 * b.1 - b.0 * a.1;
            }
            (twice / 2.0).abs()
        })
        .sum()
}

const ANNULUS: f64 = PI * (20.0 * 20.0 - 13.0 * 13.0);

fn radius_of(point: (f64, f64)) -> f64 {
    ((point.0 - 20.0).powi(2) + (point.1 - 20.0).powi(2)).sqrt()
}

fn model_slices_of(shares: &[(&str, f64)]) -> Vec<SliceView> {
    let snapshot = ring_snapshot(shares, &[("Claude", 1.0)]);
    rings(&snapshot, ShareRings::Money, SharePeriod::Week).model_slices
}

fn check_sector(commands: &str, expected_sweep: f64) {
    let ops = parse_ops(commands);
    let points: Vec<(f64, f64)> = ops
        .iter()
        .filter_map(|op| match op {
            Op::Move(x, y) | Op::Line(x, y) => Some((*x, *y)),
            Op::Arc { to, .. } => Some(*to),
            Op::Close => None,
        })
        .collect();
    assert_eq!(points.len(), 4, "{commands}");
    for (point, radius) in points.iter().zip([20.0, 20.0, 13.0, 13.0]) {
        assert!(
            (radius_of(*point) - radius).abs() < 0.003,
            "{point:?} not on radius {radius}: {commands}"
        );
    }
    let flags: Vec<(bool, bool)> = ops
        .iter()
        .filter_map(|op| match op {
            Op::Arc { large, sweep, .. } => Some((*large, *sweep)),
            _ => None,
        })
        .collect();
    assert_eq!(
        flags,
        vec![
            (expected_sweep > 180.0, true),
            (expected_sweep > 180.0, false)
        ],
        "{commands}"
    );
    let traced = trace(commands);
    for centre in traced.centres.iter().filter(|_| expected_sweep >= 5.0) {
        assert!(
            (centre.0 - 20.0).abs() < 0.05 && (centre.1 - 20.0).abs() < 0.05,
            "arc centre {centre:?} is not the ring centre: {commands}"
        );
    }
}

#[test]
fn random_slices_lie_on_the_two_radii_with_right_flags_and_area() {
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let names = ["a", "b", "c", "d", "e", "f", "g", "h"];
    for _ in 0..25 {
        let count = 2 + (next() % 7) as usize;
        let mut shares: Vec<(&str, f64)> = (0..count)
            .map(|index| (names[index], 0.5 + (next() % 10_000) as f64 / 100.0))
            .collect();
        shares.sort_by(|a, b| b.1.total_cmp(&a.1));
        let slices = model_slices_of(&shares);
        let shown: Vec<f64> = if shares.len() <= 4 {
            shares.iter().map(|share| share.1).collect()
        } else {
            let mut shown: Vec<f64> = shares.iter().take(3).map(|share| share.1).collect();
            shown.push(shares.iter().skip(3).map(|share| share.1).sum());
            shown
        };
        let total: f64 = shown.iter().sum();
        assert_eq!(slices.len(), shown.len());
        let mut area = 0.0;
        let mut start_angle: f64 = 0.0;
        for (slice, usd) in slices.iter().zip(&shown) {
            let sweep = usd / total * 360.0;
            check_sector(&slice.commands, sweep);
            let Some(Op::Move(x, y)) = parse_ops(&slice.commands).into_iter().next() else {
                panic!("no move: {}", slice.commands);
            };
            let expected_start = (
                20.0 + 20.0 * start_angle.to_radians().sin(),
                20.0 - 20.0 * start_angle.to_radians().cos(),
            );
            assert!(
                (x - expected_start.0).abs() < 0.003 && (y - expected_start.1).abs() < 0.003,
                "slice should start at {start_angle:.2}° {expected_start:?}: {}",
                slice.commands
            );
            start_angle += sweep;
            let expected = ANNULUS * sweep / 360.0;
            let got = polygon_area(&slice.commands);
            assert!(
                (got - expected).abs() < 0.02 * expected + 0.5,
                "sector {sweep:.3}° area {got:.2} != {expected:.2}: {}",
                slice.commands
            );
            area += got;
        }
        assert!(
            (area - ANNULUS).abs() < 2.0,
            "ring area {area} != {ANNULUS}"
        );
    }
}

#[test]
fn a_full_ring_leaves_the_centre_hollow_under_the_nonzero_rule() {
    let slices = model_slices_of(&[("opus", 5.0)]);
    assert_eq!(slices.len(), 1);
    let traced = trace(&slices[0].commands);
    assert_eq!(traced.omitted_arcs, 0);
    assert_eq!(winding(&traced.polygons, (20.0, 20.0)), 0, "centre filled");
    assert_ne!(winding(&traced.polygons, (20.0, 3.5)), 0, "ring top empty");
    assert_ne!(
        winding(&traced.polygons, (36.5, 20.0)),
        0,
        "ring right empty"
    );
    assert_eq!(winding(&traced.polygons, (0.5, 0.5)), 0, "corner filled");
    let area = filled_area(&slices[0].commands);
    assert!(
        (area - ANNULUS).abs() < 2.0,
        "full ring area {area} vs {ANNULUS}"
    );
}

#[test]
fn thin_slices_under_one_degree_still_draw() {
    for (big, small) in [(100.0, 0.5), (1000.0, 1.0), (1000.0, 0.1)] {
        let slices = model_slices_of(&[("big", big), ("small", small)]);
        let sweep = small / (big + small) * 360.0;
        check_sector(&slices[1].commands, sweep);
        let got = polygon_area(&slices[1].commands);
        let expected = ANNULUS * sweep / 360.0;
        assert!(
            (got - expected).abs() < 0.1 * expected + 0.01,
            "{sweep:.3}° slice area {got} != {expected}: {}",
            slices[1].commands
        );
        let big_area = polygon_area(&slices[0].commands);
        assert!(
            (big_area - (ANNULUS - expected)).abs() < 2.0,
            "big slice area {big_area}: {}",
            slices[0].commands
        );
    }
}

#[test]
fn a_dominant_model_next_to_a_fraction_of_a_cent_still_fills_the_ring() {
    let view = ring_snapshot(&[("opus", 845.20), ("haiku", 0.002)], &[("Claude", 1.0)]);
    let view = rings(&view, ShareRings::Money, SharePeriod::Week);
    assert_eq!(view.model_legend.len(), 2);
    assert_eq!(view.model_legend[1].percent, "<1%");
    assert_eq!(view.model_slices.len(), 1);
    let big = &view.model_slices[0].commands;
    let traced = trace(big);
    let area = filled_area(big);
    assert_eq!(
        traced.omitted_arcs, 0,
        "the 99.9998% slice has arcs with equal end points: {big}"
    );
    assert!(
        (area - ANNULUS).abs() < 2.0,
        "the ring is empty: area {area} of {ANNULUS}"
    );
}

#[test]
fn a_share_too_small_to_draw_is_left_out_of_the_slices_but_stays_in_the_legend() {
    let view = ring_snapshot(
        &[("opus", 845.20), ("sonnet", 0.30), ("haiku", 0.002)],
        &[("Claude", 1.0)],
    );
    let view = rings(&view, ShareRings::Money, SharePeriod::Week);
    assert_eq!(view.model_legend.len(), 3);
    assert_eq!(view.model_legend[2].percent, "<1%");
    assert_eq!(view.model_slices.len(), 2);
    let total = 845.20 + 0.30 + 0.002;
    let big_sweep = 845.20 / total * 360.0;
    let mid_sweep = 0.30 / total * 360.0;
    check_sector(&view.model_slices[0].commands, big_sweep);
    check_sector(&view.model_slices[1].commands, mid_sweep);
    for slice in &view.model_slices {
        assert_eq!(trace(&slice.commands).omitted_arcs, 0, "{}", slice.commands);
    }
    let big_area = polygon_area(&view.model_slices[0].commands);
    let big_expected = ANNULUS * big_sweep / 360.0;
    assert!(
        (big_area - big_expected).abs() < 0.02 * big_expected + 0.5,
        "dominant slice area {big_area} != {big_expected}"
    );
}
#[test]
fn unknown_limits_keep_the_ring_slot_in_every_mode_but_off() {
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let unknown = snapshot(Collapsed::Idle { usd: Some(0.0) }, LimitRings::default());
    show_collapsed(
        &island,
        &collapsed_view(
            &unknown,
            LimitRingMode::Off,
            OuterRing::FiveHour,
            true,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        ),
    );
    crate::test_platform::render_last_window(640, 200);
    let off = island.get_island_width();
    for mode in [
        LimitRingMode::Both,
        LimitRingMode::FiveHour,
        LimitRingMode::Week,
        LimitRingMode::Fuller,
    ] {
        let view = collapsed_view(
            &unknown,
            mode,
            OuterRing::FiveHour,
            true,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        );
        assert!(
            view.ring_visible,
            "{mode:?} hides the ring while limits are unknown"
        );
        show_collapsed(&island, &view);
        crate::test_platform::render_last_window(640, 200);
        assert!(
            island.get_island_width() > off,
            "{mode:?} island is as narrow as Off while limits are unknown"
        );
        assert!(!island.get_ring_known());
    }
}

fn compact_cases() -> Vec<(f64, &'static str)> {
    vec![
        (0.0, "$0"),
        (0.04, "<$0.1"),
        (0.06, "$0.1"),
        (9.4, "$9.4"),
        (9.94, "$9.9"),
        (9.96, "$10"),
        (955.2, "$955"),
        (999.4, "$999"),
        (999.6, "$1.0k"),
        (1_234.0, "$1.2k"),
        (9_940.0, "$9.9k"),
        (9_960.0, "$10k"),
        (999_400.0, "$999k"),
        (999_600.0, "$1.0M"),
        (12_300_000.0, "$12M"),
    ]
}

#[test]
fn the_compact_ring_total_never_shows_a_value_that_belongs_in_the_next_unit() {
    for (usd, expected) in compact_cases() {
        assert_eq!(compact_money(usd), expected, "the total for {usd} USD");
    }
}

#[test]
fn both_rings_of_the_same_spend_carry_the_same_total() {
    let snapshot = ring_snapshot(&[("opus", 900.0), ("sonnet", 55.2)], &[("Claude", 955.2)]);
    let view = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
    assert_eq!(view.model_total, "$955");
    assert_eq!(view.agent_total, "$955");
}

#[test]
fn each_ring_shows_the_sum_of_its_own_entries() {
    let snapshot = ring_snapshot(
        &[("opus", 900.0), ("sonnet", 55.2)],
        &[("Claude", 955.2), ("OpenCode", 44.8)],
    );
    let view = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
    assert_eq!(view.model_total, "$955");
    assert_eq!(view.agent_total, "$1.0k");
}

#[test]
fn the_token_ring_total_is_the_compact_token_sum() {
    let snapshot = token_snapshot(
        &[("opus", 250_000_000), ("sonnet", 49_000_000)],
        &[("Claude", 299_000_000)],
    );
    let view = rings(&snapshot, ShareRings::Tokens, SharePeriod::Week);
    assert_eq!(view.model_total, "299M");
    assert_eq!(view.agent_total, "299M");
    assert_eq!(view.model_total, token_amount(299_000_000));
}

#[test]
fn the_total_adds_the_models_merged_into_other() {
    let snapshot = ring_snapshot(
        &[
            ("a", 50.0),
            ("b", 20.0),
            ("c", 10.0),
            ("d", 5.0),
            ("e", 3.0),
            ("f", 2.0),
        ],
        &[("Claude", 90.0)],
    );
    let view = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
    assert_eq!(view.model_legend[3].label, "Other");
    assert_eq!(view.model_total, "$90");
    assert_ne!(
        view.model_total, "$80",
        "the total dropped the entries merged into Other"
    );
}

#[test]
fn turning_the_rings_off_leaves_both_totals_empty() {
    let snapshot = ring_snapshot(&[("opus", 955.2)], &[("Claude", 955.2)]);
    let shown = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
    assert_eq!(shown.model_total, "$955");
    assert_eq!(shown.agent_total, "$955");
    let view = rings(&snapshot, ShareRings::Off, SharePeriod::Week);
    assert_eq!(view.model_total, "");
    assert_eq!(view.agent_total, "");
    assert!(!view.shares_visible);
}

#[test]
fn a_period_that_counted_nothing_leaves_both_totals_empty() {
    let snapshot = ring_snapshot(&[("opus", 955.2)], &[("Claude", 955.2)]);
    let shown = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
    assert_eq!(shown.model_total, "$955");
    assert_eq!(shown.agent_total, "$955");
    let view = rings(&snapshot, ShareRings::Money, SharePeriod::Today);
    assert_eq!(view.model_total, "");
    assert_eq!(view.agent_total, "");
    assert!(!view.shares_visible);
}

#[test]
fn an_unknown_month_leaves_both_totals_empty() {
    let snapshot = ring_snapshot(&[("opus", 955.2)], &[("Claude", 955.2)]);
    assert!(snapshot.month_usd.is_none());
    let shown = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
    assert_eq!(shown.model_total, "$955");
    assert_eq!(shown.agent_total, "$955");
    let view = rings(&snapshot, ShareRings::Money, SharePeriod::Month);
    assert_eq!(view.model_total, "");
    assert_eq!(view.agent_total, "");
    assert!(!view.shares_visible);
}

fn token_shares_window(models: &[(&str, u64)], agents: &[(&str, u64)]) -> IslandWindow {
    let island = crate::test_platform::island_in_bundled_font();
    island.set_expansion(1.0);
    let mut snapshot = month_snapshot(&[], &[]);
    snapshot.month_models = token_share_list(models);
    snapshot.month_agents = token_share_list(agents);
    let view = expanded_view(
        &snapshot,
        utc("2026-11-25T06:20:00Z"),
        ShareRings::Tokens,
        SharePeriod::Month,
        true,
    );
    show_expanded(&island, &view);
    crate::test_platform::render_last_window(640, 200);
    island
}

#[test]
fn a_total_that_fits_the_hole_keeps_the_probe_size() {
    let island = shares_window(&[("opus", 900.0), ("sonnet", 55.2)], &[("Claude", 955.2)]);
    for (size, width, label) in [
        (
            island.get_model_total_size(),
            island.get_model_total_width(),
            "model",
        ),
        (
            island.get_agent_total_size(),
            island.get_agent_total_width(),
            "agent",
        ),
    ] {
        assert!(
            width > 0.0,
            "the {label} total was measured as no width at all"
        );
        assert!(
            (size - 10.0).abs() < 0.01,
            "the {label} total \"$955\" is {width}px wide, it fits the hole yet is drawn at {size}px"
        );
        assert!(
            (width - 22.0).abs() < 0.5,
            "\"$955\" in the {label} hole measures {width}px at 10px and the 600 weight, \
             it is 22px there: the drawn text is not the text the probe measured"
        );
        assert!(
            width <= TOTAL_ROOM + 0.01,
            "the {label} total is {width}px wide, the hole offers only {TOTAL_ROOM}px at 10px"
        );
    }
}

#[test]
fn a_wide_total_shrinks_to_fit_the_hole() {
    for (island, label) in [
        (
            token_shares_window(
                &[("opus", 250_000_000), ("sonnet", 49_000_000)],
                &[("Claude", 299_000_000)],
            ),
            "299M",
        ),
        (
            shares_window(&[("opus", 120_000.0)], &[("Claude", 120_000.0)]),
            "$120k",
        ),
    ] {
        for (size, width, ring) in [
            (
                island.get_model_total_size(),
                island.get_model_total_width(),
                "model",
            ),
            (
                island.get_agent_total_size(),
                island.get_agent_total_width(),
                "agent",
            ),
        ] {
            assert!(
                size < 10.0,
                "{label} in the {ring} ring is drawn at the full 10px although it is {width}px wide"
            );
            assert!(
                size >= 8.0,
                "{label} in the {ring} ring shrank to {size}px, below the 8px floor"
            );
            assert!(
                width <= TOTAL_ROOM + 0.5,
                "{label} in the {ring} ring is still {width}px wide, the hole offers {TOTAL_ROOM}px"
            );
        }
    }
}

#[test]
fn the_total_in_the_hole_never_makes_the_panel_taller() {
    let island = shares_window(&[("opus", 900.0), ("sonnet", 55.2)], &[("Claude", 955.2)]);
    assert!(island.get_shares_visible(), "the share line is not drawn");
    let buffer = crate::test_platform::render_last_window_to_buffer(640, 200);
    assert!(
        hole_has_ink(&buffer, left_ring_centre(&island, &buffer)),
        "the panel height is compared while no total is drawn in the hole at all"
    );
    let with_totals = island.get_expanded_height();
    island.set_model_total(String::new().into());
    island.set_agent_total(String::new().into());
    crate::test_platform::render_last_window(640, 200);
    let without_totals = island.get_expanded_height();
    assert!(with_totals > 0.0, "the panel has no height at all");
    assert_eq!(
        with_totals, without_totals,
        "the totals in the holes changed the panel height: {with_totals}px with them, \
         {without_totals}px without them"
    );
}

fn saturated(pixel: &slint::Rgb8Pixel) -> bool {
    let brightest = pixel
        .r
        .max(pixel.g)
        .max(pixel.b)
        .saturating_sub(pixel.r.min(pixel.g).min(pixel.b));
    brightest > 40
}

fn bright(pixel: &slint::Rgb8Pixel) -> bool {
    pixel.r > 0xc0 && pixel.g > 0xc0 && pixel.b > 0xc0
}

fn left_ring_centre(island: &IslandWindow, buffer: &[slint::Rgb8Pixel]) -> (usize, usize) {
    let left = (island.get_island_x() + 2.0) as usize;
    let right = (island.get_island_x() + 60.0) as usize;
    let mut bands: Vec<(usize, usize, usize, usize)> = Vec::new();
    for (index, pixel) in buffer.iter().enumerate() {
        let x = index % 640;
        let y = index / 640;
        if x < left || x > right || !saturated(pixel) {
            continue;
        }
        match bands.last_mut() {
            Some(band) if y <= band.1 + 1 => {
                band.1 = y;
                band.2 = band.2.min(x);
                band.3 = band.3.max(x);
            }
            _ => bands.push((y, y, x, x)),
        }
    }
    let (top, bottom, from, to) = bands
        .into_iter()
        .max_by_key(|(top, bottom, _, _)| *bottom - *top)
        .expect("no coloured share ring on the left of the panel");
    let height = bottom - top + 1;
    let width = to - from + 1;
    assert!(
        (35..=45).contains(&height),
        "the tallest coloured block on the left is {height} rows tall at y {top}..={bottom}: \
         it is not the 40 row share ring"
    );
    assert!(
        (35..=45).contains(&width),
        "the share ring is {width} pixels wide at x {from}..={to}: it is not the 40 pixel ring"
    );
    ((from + to) / 2, (top + bottom) / 2)
}

fn hole_has_ink(buffer: &[slint::Rgb8Pixel], centre: (usize, usize)) -> bool {
    let (centre_x, centre_y) = centre;
    (-4..=4).any(|dy| {
        (-4..=4).any(|dx| {
            let x = (centre_x as isize + dx) as usize;
            let y = (centre_y as isize + dy) as usize;
            bright(&buffer[y * 640 + x])
        })
    })
}

#[test]
fn the_total_is_painted_in_the_hole_of_the_ring() {
    let island = shares_window(&[("opus", 900.0), ("sonnet", 55.2)], &[("Claude", 955.2)]);
    let buffer = crate::test_platform::render_last_window_to_buffer(640, 200);
    let centre = left_ring_centre(&island, &buffer);
    assert!(
        hole_has_ink(&buffer, centre),
        "nothing white is drawn in the hole of the left ring at {centre:?}: the total \"$955\" is missing"
    );
    island.set_model_total(String::new().into());
    crate::test_platform::render_last_window(640, 200);
    let buffer = crate::test_platform::render_last_window_to_buffer(640, 200);
    let centre = left_ring_centre(&island, &buffer);
    assert!(
        !hole_has_ink(&buffer, centre),
        "an empty total still draws ink in the hole of the left ring at {centre:?}"
    );
}

#[test]
fn an_empty_total_takes_no_room_in_the_hole() {
    let island = shares_window(&[("opus", 900.0), ("sonnet", 55.2)], &[("Claude", 955.2)]);
    let full = island.get_model_total_width();
    assert!(
        full > TOTAL_ROOM / 2.0,
        "\"$955\" should use most of the {TOTAL_ROOM}px hole, it takes {full}px"
    );
    island.set_model_total(String::new().into());
    island.set_agent_total(String::new().into());
    crate::test_platform::render_last_window(640, 200);
    let empty = island.get_model_total_width();
    assert!(
        empty * 4.0 < full,
        "an empty total still takes {empty}px of the hole while \"$955\" takes {full}px"
    );
}

fn shares_row_centre(island: &IslandWindow) -> slint::LogicalPosition {
    slint::LogicalPosition::new(
        island.get_shares_row_x() + island.get_shares_row_width() / 2.0,
        island.get_shares_row_y() + island.get_shares_row_height() / 2.0,
    )
}

#[test]
fn the_shares_row_reports_hover_once_in_and_once_out() {
    let island = shares_window(&[("opus", 1014.4)], &[("Claude", 1021.0)]);
    assert!(island.get_shares_row_height() > 0.0, "the row has no box");
    assert!(
        island.get_shares_row_y() < island.get_refresh_link_y(),
        "the shares row must sit above the refresh line, not at {}",
        island.get_shares_row_y()
    );
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    island.on_shares_hover(move |hovered| {
        sink.borrow_mut().push(hovered);
    });
    let window = island.window();
    let centre = shares_row_centre(&island);
    window.dispatch_event(WindowEvent::PointerMoved { position: centre });
    assert_eq!(
        *events.borrow(),
        vec![true],
        "entering the row must report once"
    );
    window.dispatch_event(WindowEvent::PointerMoved { position: centre });
    assert_eq!(
        *events.borrow(),
        vec![true],
        "moving inside must not report again"
    );
    window.dispatch_event(WindowEvent::PointerExited);
    assert_eq!(*events.borrow(), vec![true, false]);
    let refresh = slint::LogicalPosition::new(
        island.get_refresh_link_x() + island.get_refresh_link_width() / 2.0,
        island.get_refresh_link_y() + island.get_refresh_link_height() / 2.0,
    );
    window.dispatch_event(WindowEvent::PointerMoved { position: refresh });
    assert_eq!(
        *events.borrow(),
        vec![true, false],
        "the pointer outside the row must not report again"
    );
}

#[test]
fn a_press_on_the_shares_row_presses_and_releases_the_drag() {
    let island = shares_window(&[("opus", 1014.4)], &[("Claude", 1021.0)]);
    let presses = Rc::new(Cell::new(0));
    let releases = Rc::new(Cell::new(0));
    let moves = Rc::new(Cell::new(0));
    let press_counter = presses.clone();
    let release_counter = releases.clone();
    let move_counter = moves.clone();
    island.on_drag_pressed(move || {
        press_counter.set(press_counter.get() + 1);
    });
    island.on_drag_released(move || {
        release_counter.set(release_counter.get() + 1);
    });
    island.on_drag_moved(move || {
        move_counter.set(move_counter.get() + 1);
    });
    let position = shares_row_centre(&island);
    let button = slint::platform::PointerEventButton::Left;
    let window = island.window();
    window.dispatch_event(WindowEvent::PointerMoved { position });
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    let dragged = slint::LogicalPosition::new(position.x + 6.0, position.y);
    window.dispatch_event(WindowEvent::PointerMoved { position: dragged });
    window.dispatch_event(WindowEvent::PointerReleased {
        position: dragged,
        button,
    });
    window.dispatch_event(WindowEvent::PointerExited);
    assert_eq!(presses.get(), 1, "the press never reached the drag");
    assert_eq!(releases.get(), 1, "the release never reached the drag");
    assert!(
        moves.get() >= 1,
        "moving over the row never reached the drag"
    );
}

#[test]
fn the_island_never_wants_the_cursor_for_the_shares_row() {
    let island = shares_window(&[("opus", 1014.4)], &[("Claude", 1021.0)]);
    let window = island.window();
    window.dispatch_event(WindowEvent::PointerMoved {
        position: shares_row_centre(&island),
    });
    assert!(!island.get_wants_pointer());
    window.dispatch_event(WindowEvent::PointerExited);
}

#[test]
fn equal_legend_rows_keep_the_panel_the_same_height_whatever_shows() {
    let wide = shares_window(
        &[
            ("opus", 9.0),
            ("sonnet", 8.0),
            ("haiku", 7.0),
            ("qwen", 6.0),
        ],
        &[("Claude", 30.0)],
    );
    assert_eq!(
        wide.get_share_legend_rows(),
        4,
        "show_expanded must push the largest legend length into the window"
    );
    let narrow = shares_window(&[("opus", 9.0), ("sonnet", 8.0)], &[("Claude", 30.0)]);
    assert_eq!(narrow.get_share_legend_rows(), 2);
    narrow.set_share_legend_rows(4);
    wide.set_share_legend_rows(4);
    assert_eq!(
        wide.get_expanded_height(),
        narrow.get_expanded_height(),
        "a two-name legend must reserve the same height as a four-name one"
    );
}

fn flip_island() -> IslandWindow {
    let island = crate::test_platform::island_in_bundled_font();
    island.set_expansion(1.0);
    island
}

fn flip_snapshot() -> IslandSnapshot {
    let mut snapshot = snapshot(Collapsed::Idle { usd: Some(0.0) }, LimitRings::default());
    snapshot.week_models = [("opus", 10.0, 300_u64), ("sonnet", 5.0, 100)]
        .into_iter()
        .map(|(label, usd, tokens)| Share {
            label: label.to_string(),
            usd,
            tokens,
        })
        .collect();
    snapshot
}

fn flipped_shares_view(rings: ShareRings) -> ExpandedView {
    expanded_view(
        &flip_snapshot(),
        utc("2026-11-25T06:20:00Z"),
        rings,
        SharePeriod::Week,
        false,
    )
}

fn slice_commands(slices: &ModelRc<crate::ShareSlice>) -> Vec<String> {
    (0..slices.row_count())
        .map(|index| {
            slices
                .row_data(index)
                .map(|slice| slice.commands.to_string())
                .unwrap_or_default()
        })
        .collect()
}

#[test]
fn flipping_the_rings_rolls_from_the_texts_that_were_on_screen() {
    let island = flip_island();
    let odometers = IslandOdometers::default();
    odometers.show_expanded(&island, &flipped_shares_view(ShareRings::Tokens));
    odometers.flip_expanded(&island, &flipped_shares_view(ShareRings::Money));
    assert_eq!(island.get_share_roll(), 0.0, "the flip must start the roll");
    assert!(odometers.flip_running(), "the flip must run the animation");
    let legend = island.get_model_legend();
    let first = legend.row_data(0).expect("the opus row");
    assert_eq!(first.previous_amount.to_string(), "300");
    assert_eq!(first.amount.to_string(), "$10");
    assert_eq!(first.previous_percent.to_string(), "75%");
    assert_eq!(first.percent.to_string(), "67%");
    let second = legend.row_data(1).expect("the sonnet row");
    assert_eq!(second.previous_amount.to_string(), "100");
    assert_eq!(second.amount.to_string(), "$5.0");
    assert_eq!(island.get_model_previous_total().to_string(), "400");
    assert_eq!(island.get_model_total().to_string(), "$15");
    assert_eq!(island.get_agent_previous_total().to_string(), "");
    odometers.stop_flip();
}

#[test]
fn a_data_tick_during_the_flip_updates_rows_but_not_the_slices_or_the_roll() {
    let island = flip_island();
    let odometers = IslandOdometers::default();
    odometers.show_expanded(&island, &flipped_shares_view(ShareRings::Tokens));
    odometers.flip_expanded(&island, &flipped_shares_view(ShareRings::Money));
    let slices_before = slice_commands(&island.get_model_slices());
    let roll_before = island.get_share_roll();
    let mut newer = flipped_shares_view(ShareRings::Money);
    newer.model_legend[0].amount = "$12".to_string();
    newer.model_total = "$17".to_string();
    newer.model_slices.clear();
    odometers.show_expanded(&island, &newer);
    assert_eq!(
        island.get_share_roll(),
        roll_before,
        "a tick during the animation must not touch the roll"
    );
    assert_eq!(
        slice_commands(&island.get_model_slices()),
        slices_before,
        "a tick during the animation must not touch the slices"
    );
    let legend = island.get_model_legend();
    let first = legend.row_data(0).expect("the opus row");
    assert_eq!(
        first.previous_amount.to_string(),
        "300",
        "the previous texts must stay the ones captured at the flip start"
    );
    assert_eq!(first.amount.to_string(), "$12");
    assert_eq!(island.get_model_previous_total().to_string(), "400");
    assert_eq!(island.get_model_total().to_string(), "$17");
    odometers.stop_flip();
}

#[test]
fn a_second_flip_rolls_from_the_texts_shown_by_the_first() {
    let island = flip_island();
    let odometers = IslandOdometers::default();
    odometers.show_expanded(&island, &flipped_shares_view(ShareRings::Tokens));
    odometers.flip_expanded(&island, &flipped_shares_view(ShareRings::Money));
    odometers.flip_expanded(&island, &flipped_shares_view(ShareRings::Tokens));
    assert_eq!(island.get_share_roll(), 0.0);
    let legend = island.get_model_legend();
    let first = legend.row_data(0).expect("the opus row");
    assert_eq!(
        first.previous_amount.to_string(),
        "$10",
        "the second flip must roll from the money texts shown by the first"
    );
    assert_eq!(first.amount.to_string(), "300");
    assert_eq!(island.get_model_previous_total().to_string(), "$15");
    assert_eq!(island.get_model_total().to_string(), "400");
    odometers.stop_flip();
}

#[test]
fn a_shown_view_without_a_flip_keeps_the_roll_finished() {
    let island = flip_island();
    let odometers = IslandOdometers::default();
    odometers.show_expanded(&island, &flipped_shares_view(ShareRings::Money));
    assert_eq!(island.get_share_roll(), 1.0);
    assert!(
        !odometers.flip_running(),
        "an ordinary data tick must not start the animation"
    );
    let legend = island.get_model_legend();
    let first = legend.row_data(0).expect("the opus row");
    assert_eq!(first.previous_amount.to_string(), first.amount.to_string());
    assert_eq!(
        first.previous_percent.to_string(),
        first.percent.to_string()
    );
    assert_eq!(
        island.get_model_previous_total().to_string(),
        island.get_model_total().to_string()
    );
}

#[test]
fn long_previous_texts_move_no_measured_width_at_the_rest_roll() {
    let island = shares_window(&[("opus", 900.0), ("sonnet", 55.2)], &[("Claude", 955.2)]);
    let before = (
        island.get_model_names_width(),
        island.get_model_amounts_preferred(),
        island.get_model_total_width(),
        island.get_expanded_height(),
    );
    let legend = island.get_model_legend();
    let rows: Vec<LegendEntry> = (0..legend.row_count())
        .map(|index| {
            let mut entry = legend.row_data(index).expect("a legend row");
            entry.previous_amount = "$123,456.78".into();
            entry.previous_percent = "100%".into();
            entry
        })
        .collect();
    island.set_model_legend(ModelRc::from(Rc::new(VecModel::from(rows))));
    crate::test_platform::render_last_window(ISLAND_W, ISLAND_H);
    let after = (
        island.get_model_names_width(),
        island.get_model_amounts_preferred(),
        island.get_model_total_width(),
        island.get_expanded_height(),
    );
    assert_eq!(
        after, before,
        "a longer previous text changed a measured width: {before:?} became {after:?}"
    );
}
