use super::speed_switches::live_snapshot_with_row;
use super::*;
use magic_island_settings::{LIMIT_RING, OUTER_RING, SHARE_PERIOD, SHARE_RINGS, TIME_MARK};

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
