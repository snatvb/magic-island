use super::*;
use crate::bridge::UNKNOWN_TOTAL;
use magic_island_domain::limits::LimitKind;
use magic_island_domain::period::Period;
use magic_island_ui_kit::ring::RingTone;
use std::collections::BTreeSet;

fn snapshot(collapsed: Collapsed, rings: LimitRings) -> IslandSnapshot {
    IslandSnapshot {
        collapsed,
        period: Period::default(),
        live_tokens_per_second: None,
        combined: None,
        rows: Vec::new(),
        machines: Vec::new(),
        limit_groups: Vec::new(),
        own_machine: None,
        other_limits: Vec::new(),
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

fn two_windows() -> LimitRings {
    LimitRings {
        five_hour: Some(ring(96.0)),
        week: Some(week_ring(30.0)),
        fuller: Some(ring(96.0)),
    }
}

#[test]
fn a_running_snapshot_shows_marks_dollars_count_and_ring() {
    let snapshot = snapshot(
        running(vec![Provider::Claude], 29.994, 2),
        LimitRings {
            five_hour: None,
            week: None,
            fuller: Some(ring(62.5)),
        },
    );
    assert_eq!(
        collapsed_view(
            &snapshot,
            LimitRingMode::Fuller,
            OuterRing::FiveHour,
            true,
            IslandSpeedMode::Throughput,
            TimeMark::On
        ),
        CollapsedView {
            running: true,
            amount: "$29.99".to_string(),
            speed: String::new(),
            count: 2,
            providers: vec!["claude".to_string()],
            ring_visible: true,
            has_inner: false,
            outer_ring: Some(RingView {
                left_percent: 37.5,
                tone: RingTone::Calm,
                mark_percent: None
            }),
            inner_ring: None,
            mark_line: true,
        }
    );
}

#[test]
fn an_idle_pill_without_a_total_shows_a_dash() {
    let snapshot = snapshot(Collapsed::Idle { usd: None }, LimitRings::default());
    let view = collapsed_view(
        &snapshot,
        LimitRingMode::Off,
        OuterRing::FiveHour,
        false,
        IslandSpeedMode::Throughput,
        TimeMark::Off,
    );
    assert_eq!(view.amount, UNKNOWN_TOTAL);
    assert!(!view.running);
}

#[test]
fn an_idle_snapshot_shows_todays_dollars_alone() {
    let snapshot = snapshot(Collapsed::Idle { usd: Some(214.73) }, LimitRings::default());
    assert_eq!(
        collapsed_view(
            &snapshot,
            LimitRingMode::Both,
            OuterRing::FiveHour,
            true,
            IslandSpeedMode::Throughput,
            TimeMark::On
        ),
        CollapsedView {
            running: false,
            amount: "$214.73".to_string(),
            speed: String::new(),
            count: 0,
            providers: Vec::new(),
            ring_visible: true,
            has_inner: true,
            outer_ring: None,
            inner_ring: None,
            mark_line: true,
        }
    );
}

#[test]
fn a_known_ring_at_zero_used_is_full() {
    let snapshot = snapshot(
        Collapsed::Idle { usd: Some(0.0) },
        LimitRings {
            five_hour: None,
            week: None,
            fuller: Some(ring(0.0)),
        },
    );
    assert_eq!(
        collapsed_view(
            &snapshot,
            LimitRingMode::Fuller,
            OuterRing::FiveHour,
            true,
            IslandSpeedMode::Throughput,
            TimeMark::On
        )
        .outer_ring,
        Some(RingView {
            left_percent: 100.0,
            tone: RingTone::Calm,
            mark_percent: None
        })
    );
}

#[test]
fn both_mode_draws_the_five_hour_outside_and_the_week_inside() {
    let snapshot = snapshot(Collapsed::Idle { usd: Some(0.0) }, two_windows());
    let view = collapsed_view(
        &snapshot,
        LimitRingMode::Both,
        OuterRing::FiveHour,
        true,
        IslandSpeedMode::Throughput,
        TimeMark::On,
    );
    assert!(view.has_inner, "both mode must draw the inner ring too");
    assert_eq!(
        view.outer_ring,
        Some(RingView {
            left_percent: 4.0,
            tone: RingTone::Danger,
            mark_percent: None
        })
    );
    assert_eq!(
        view.inner_ring,
        Some(RingView {
            left_percent: 70.0,
            tone: RingTone::Calm,
            mark_percent: None
        })
    );
}

#[test]
fn the_outer_ring_choice_moves_the_week_outside_and_the_five_hour_inside() {
    let snapshot = snapshot(Collapsed::Idle { usd: Some(0.0) }, two_windows());
    let view = collapsed_view(
        &snapshot,
        LimitRingMode::Both,
        OuterRing::Week,
        true,
        IslandSpeedMode::Throughput,
        TimeMark::On,
    );
    assert_eq!(
        view.outer_ring,
        Some(RingView {
            left_percent: 70.0,
            tone: RingTone::Calm,
            mark_percent: None
        })
    );
    assert_eq!(
        view.inner_ring,
        Some(RingView {
            left_percent: 4.0,
            tone: RingTone::Danger,
            mark_percent: None
        })
    );
}

#[test]
fn each_single_mode_shows_only_its_own_window() {
    let snapshot = snapshot(Collapsed::Idle { usd: Some(0.0) }, two_windows());
    let five = collapsed_view(
        &snapshot,
        LimitRingMode::FiveHour,
        OuterRing::Week,
        true,
        IslandSpeedMode::Throughput,
        TimeMark::On,
    );
    assert!(!five.has_inner);
    assert_eq!(
        five.outer_ring,
        Some(RingView {
            left_percent: 4.0,
            tone: RingTone::Danger,
            mark_percent: None
        })
    );
    assert_eq!(five.inner_ring, None);
    let week = collapsed_view(
        &snapshot,
        LimitRingMode::Week,
        OuterRing::FiveHour,
        true,
        IslandSpeedMode::Throughput,
        TimeMark::On,
    );
    assert!(!week.has_inner);
    assert_eq!(
        week.outer_ring,
        Some(RingView {
            left_percent: 70.0,
            tone: RingTone::Calm,
            mark_percent: None
        })
    );
    assert_eq!(week.inner_ring, None);
    let fuller = collapsed_view(
        &snapshot,
        LimitRingMode::Fuller,
        OuterRing::Week,
        true,
        IslandSpeedMode::Throughput,
        TimeMark::On,
    );
    assert!(!fuller.has_inner);
    assert_eq!(
        fuller.outer_ring,
        Some(RingView {
            left_percent: 4.0,
            tone: RingTone::Danger,
            mark_percent: None
        })
    );
    assert_eq!(fuller.inner_ring, None);
}

#[test]
fn off_mode_shows_no_ring_at_all() {
    let snapshot = snapshot(Collapsed::Idle { usd: Some(0.0) }, two_windows());
    let view = collapsed_view(
        &snapshot,
        LimitRingMode::Off,
        OuterRing::FiveHour,
        true,
        IslandSpeedMode::Throughput,
        TimeMark::On,
    );
    assert!(!view.has_inner);
    assert_eq!(view.outer_ring, None);
    assert_eq!(view.inner_ring, None);
}

#[test]
fn an_unknown_side_keeps_only_its_track() {
    let snapshot = snapshot(
        Collapsed::Idle { usd: Some(0.0) },
        LimitRings {
            five_hour: Some(ring(60.0)),
            week: None,
            fuller: Some(ring(60.0)),
        },
    );
    let view = collapsed_view(
        &snapshot,
        LimitRingMode::Both,
        OuterRing::FiveHour,
        true,
        IslandSpeedMode::Throughput,
        TimeMark::On,
    );
    assert!(view.has_inner, "the unknown inner side must keep its track");
    assert_eq!(view.inner_ring, None);
    assert_eq!(
        view.outer_ring,
        Some(RingView {
            left_percent: 40.0,
            tone: RingTone::Calm,
            mark_percent: None
        })
    );
}

#[test]
fn the_demo_alternates_running_and_idle() {
    assert!(demo_view(0).running);
    assert_eq!(demo_view(0).providers, vec!["claude".to_string()]);
    assert_eq!(demo_view(0).count, 2);
    assert!(!demo_view(1).running);
    assert!(demo_view(1).providers.is_empty());
    assert_eq!(demo_view(1).count, 0);
}

#[test]
fn the_demo_ring_empties_step_by_step_then_refills() {
    let left: Vec<f64> = (0..9)
        .filter_map(|step| demo_view(step).outer_ring.map(|ring| ring.left_percent))
        .collect();
    assert_eq!(
        left,
        vec![100.0, 87.5, 75.0, 62.5, 50.0, 37.5, 25.0, 12.5, 100.0]
    );
}

#[test]
fn a_running_session_that_cost_nothing_still_counts() {
    let snapshot = snapshot(
        running(vec![Provider::Claude], 0.0, 1),
        LimitRings::default(),
    );
    let view = collapsed_view(
        &snapshot,
        LimitRingMode::Fuller,
        OuterRing::FiveHour,
        true,
        IslandSpeedMode::Throughput,
        TimeMark::On,
    );
    assert_eq!(view.amount, "$0.00");
    assert_eq!(view.count, 1);
}

#[test]
fn the_island_carries_the_live_speed_only_while_something_runs() {
    let mut live = snapshot(
        running(vec![Provider::Claude], 5.0, 1),
        LimitRings::default(),
    );
    live.live_tokens_per_second = Some(240.0);
    let view = collapsed_view(
        &live,
        LimitRingMode::Off,
        OuterRing::FiveHour,
        true,
        IslandSpeedMode::Throughput,
        TimeMark::On,
    );
    assert_eq!(view.speed, "240 t/s");
    let mut idle = snapshot(Collapsed::Idle { usd: Some(5.0) }, LimitRings::default());
    idle.live_tokens_per_second = Some(240.0);
    let view = collapsed_view(
        &idle,
        LimitRingMode::Off,
        OuterRing::FiveHour,
        true,
        IslandSpeedMode::Throughput,
        TimeMark::On,
    );
    assert_eq!(
        view.speed, "",
        "the island must stay as it was while nothing runs"
    );
}
