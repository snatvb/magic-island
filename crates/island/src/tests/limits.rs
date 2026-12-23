use crate::fixtures::{snapshot, snapshot_from, utc};
use crate::*;
use magic_island_domain::limits::{LimitKind, LimitWindow, PaceVerdict};
use magic_island_domain::session::Provider;
use magic_island_settings::SpeedWindows;
use std::collections::BTreeMap;

fn five_hour(used_percent: f64, resets_at: &str) -> LimitWindow {
    LimitWindow {
        kind: LimitKind::FiveHour,
        used_percent,
        window_minutes: 300,
        resets_at: Some(utc(resets_at)),
    }
}

fn seven_day(used_percent: f64, resets_at: &str) -> LimitWindow {
    LimitWindow {
        kind: LimitKind::SevenDay,
        used_percent,
        window_minutes: 10080,
        resets_at: Some(utc(resets_at)),
    }
}

fn fixture_windows() -> Vec<LimitWindow> {
    vec![
        LimitWindow {
            kind: LimitKind::FiveHour,
            used_percent: 23.0,
            window_minutes: 300,
            resets_at: Some(utc("2026-11-30T23:49:59.848929+00:00")),
        },
        LimitWindow {
            kind: LimitKind::SevenDay,
            used_percent: 18.5,
            window_minutes: 10080,
            resets_at: Some(utc("2026-12-06T00:59:59.848947+00:00")),
        },
        LimitWindow {
            kind: LimitKind::SevenDayModel("fable".to_string()),
            used_percent: 0.0,
            window_minutes: 10080,
            resets_at: Some(utc("2026-12-06T01:00:00+00:00")),
        },
    ]
}

fn plan_bars(snapshot: &IslandSnapshot) -> Vec<LimitBar> {
    snapshot
        .limit_groups
        .iter()
        .flat_map(LimitGroup::plan_bars)
        .cloned()
        .collect()
}

fn model_window(name: &str, used_percent: f64) -> LimitWindow {
    LimitWindow {
        kind: LimitKind::SevenDayModel(name.to_string()),
        used_percent,
        window_minutes: 10080,
        resets_at: Some(utc("2026-12-06T12:00:00+00:00")),
    }
}

#[test]
fn bars_follow_five_hour_then_seven_day_whatever_the_input_order() {
    let five = five_hour(50.0, "2026-11-30T14:30:00Z");
    let seven = seven_day(20.0, "2026-12-04T00:00:00Z");
    let snapshot = snapshot(&[], &[seven, five], "2026-11-30T12:00:00Z", 0);
    assert_eq!(plan_bars(&snapshot).len(), 2);
    assert_eq!(
        plan_bars(&snapshot)[0],
        LimitBar {
            kind: LimitKind::FiveHour,
            remaining_percent: 50.0,
            time_left_percent: 50.0,
            verdict: PaceVerdict::OnTrack,
            resets_at: Some(utc("2026-11-30T14:30:00Z")),
        }
    );
    assert_eq!(
        plan_bars(&snapshot)[1],
        LimitBar {
            kind: LimitKind::SevenDay,
            remaining_percent: 80.0,
            time_left_percent: 50.0,
            verdict: PaceVerdict::Under,
            resets_at: Some(utc("2026-12-04T00:00:00Z")),
        }
    );
}

#[test]
fn a_missing_window_is_skipped_in_bars() {
    let five = five_hour(50.0, "2026-11-30T14:30:00Z");
    let snapshot = snapshot(&[], &[five], "2026-11-30T12:00:00Z", 0);
    assert_eq!(plan_bars(&snapshot).len(), 1);
    assert_eq!(plan_bars(&snapshot)[0].kind, LimitKind::FiveHour);
}

#[test]
fn a_ring_carries_the_same_time_left_as_the_bar_of_its_window() {
    let limits = fixture_windows();
    let snapshot = snapshot(&[], &limits, "2026-11-30T12:00:00Z", 0);
    let five_hour = snapshot.rings.five_hour.as_ref().expect("five hour ring");
    assert!(
        (five_hour.time_left_percent - plan_bars(&snapshot)[0].time_left_percent).abs() < 1e-9,
        "{:?} against {:?}",
        five_hour.time_left_percent,
        plan_bars(&snapshot)[0].time_left_percent
    );
    let week = snapshot.rings.week.as_ref().expect("week ring");
    assert!(
        (week.time_left_percent - plan_bars(&snapshot)[1].time_left_percent).abs() < 1e-9,
        "{:?} against {:?}",
        week.time_left_percent,
        plan_bars(&snapshot)[1].time_left_percent
    );
    assert!(
        (week.time_left_percent - 100.0 * 133.0 / 168.0).abs() < 1e-3,
        "{:?}",
        week.time_left_percent
    );
    assert!(
        (five_hour.time_left_percent - (100.0 - five_hour.used_percent)).abs() > 0.01,
        "the mark would just mirror the ring fill: {:?}",
        five_hour.time_left_percent
    );
}

fn ring_shape(ring: &Option<LimitRing>) -> Option<(LimitKind, f64)> {
    ring.as_ref()
        .map(|ring| (ring.kind.clone(), ring.used_percent))
}

#[test]
fn fixture_limits_give_two_bars_and_the_five_hour_ring() {
    let limits = fixture_windows();
    let snapshot = snapshot(&[], &limits, "2026-11-30T12:00:00Z", 0);
    assert_eq!(plan_bars(&snapshot).len(), 2);
    assert_eq!(plan_bars(&snapshot)[0].kind, LimitKind::FiveHour);
    assert_eq!(plan_bars(&snapshot)[1].kind, LimitKind::SevenDay);
    assert_eq!(
        ring_shape(&snapshot.rings.five_hour),
        Some((LimitKind::FiveHour, 23.0))
    );
    assert_eq!(
        ring_shape(&snapshot.rings.fuller),
        Some((LimitKind::FiveHour, 23.0))
    );
}

#[test]
fn the_ring_can_come_from_a_model_window() {
    let limits = vec![
        five_hour(23.0, "2026-11-30T14:30:00Z"),
        seven_day(18.5, "2026-12-03T00:00:00Z"),
        model_window("fable", 95.0),
    ];
    let snapshot = snapshot(&[], &limits, "2026-11-30T12:00:00Z", 0);
    assert_eq!(plan_bars(&snapshot).len(), 2);
    assert_eq!(
        ring_shape(&snapshot.rings.fuller),
        Some((LimitKind::SevenDayModel("fable".to_string()), 95.0))
    );
    assert_eq!(
        ring_shape(&snapshot.rings.week),
        Some((LimitKind::SevenDay, 18.5))
    );
}

#[test]
fn model_windows_reach_the_usage_window_but_not_the_island_bars() {
    let limits = vec![
        five_hour(23.0, "2026-11-30T14:30:00Z"),
        seven_day(18.5, "2026-12-03T00:00:00Z"),
        model_window("fable", 95.0),
    ];
    let snapshot = snapshot(&[], &limits, "2026-11-30T12:00:00Z", 0);
    let island_kinds: Vec<LimitKind> = plan_bars(&snapshot)
        .iter()
        .map(|bar| bar.kind.clone())
        .collect();
    assert_eq!(island_kinds, [LimitKind::FiveHour, LimitKind::SevenDay]);
    let usage_kinds: Vec<LimitKind> = snapshot.limit_groups[0]
        .bars
        .iter()
        .map(|bar| bar.kind.clone())
        .collect();
    assert_eq!(
        usage_kinds,
        [
            LimitKind::FiveHour,
            LimitKind::SevenDay,
            LimitKind::SevenDayModel("fable".to_string()),
        ]
    );
    let fable = &snapshot.limit_groups[0].bars[2];
    assert!((fable.remaining_percent - 5.0).abs() < 1e-9);
    assert_eq!(fable.resets_at, Some(utc("2026-12-06T12:00:00+00:00")));
}

#[test]
fn model_windows_alone_give_no_bars() {
    let limits = vec![model_window("opus", 90.0)];
    let snapshot = snapshot(&[], &limits, "2026-11-30T12:00:00Z", 0);
    assert!(plan_bars(&snapshot).is_empty());
    assert_eq!(
        ring_shape(&snapshot.rings.fuller),
        Some((LimitKind::SevenDayModel("opus".to_string()), 90.0))
    );
}

#[test]
fn both_limit_windows_fill_their_own_ring() {
    let limits = vec![
        five_hour(60.0, "2026-11-30T14:30:00Z"),
        seven_day(25.0, "2026-12-03T00:00:00Z"),
    ];
    let snapshot = snapshot(&[], &limits, "2026-11-30T12:00:00Z", 0);
    assert_eq!(
        ring_shape(&snapshot.rings.five_hour),
        Some((LimitKind::FiveHour, 60.0))
    );
    assert_eq!(
        ring_shape(&snapshot.rings.week),
        Some((LimitKind::SevenDay, 25.0))
    );
    assert_eq!(
        ring_shape(&snapshot.rings.fuller),
        Some((LimitKind::FiveHour, 60.0))
    );
}

#[test]
fn fuller_takes_the_week_when_it_is_the_more_spent_window() {
    let limits = vec![
        five_hour(20.0, "2026-11-30T14:30:00Z"),
        seven_day(80.0, "2026-12-03T00:00:00Z"),
    ];
    let snapshot = snapshot(&[], &limits, "2026-11-30T12:00:00Z", 0);
    assert_eq!(
        ring_shape(&snapshot.rings.fuller),
        Some((LimitKind::SevenDay, 80.0))
    );
    assert_eq!(snapshot.rings.five_hour.unwrap().used_percent, 20.0);
}

#[test]
fn a_single_week_window_fills_only_its_ring_and_fuller() {
    let limits = vec![seven_day(30.0, "2026-12-03T00:00:00Z")];
    let snapshot = snapshot(&[], &limits, "2026-11-30T12:00:00Z", 0);
    assert_eq!(snapshot.rings.five_hour, None);
    assert_eq!(snapshot.rings.week.unwrap().used_percent, 30.0);
    assert_eq!(snapshot.rings.fuller.unwrap().kind, LimitKind::SevenDay);
}

#[test]
fn a_model_window_never_fills_the_week_ring() {
    let limits = vec![
        model_window("fable", 95.0),
        five_hour(10.0, "2026-11-30T14:30:00Z"),
    ];
    let snapshot = snapshot(&[], &limits, "2026-11-30T12:00:00Z", 0);
    assert_eq!(snapshot.rings.week, None);
    assert_eq!(snapshot.rings.five_hour.unwrap().used_percent, 10.0);
    assert_eq!(snapshot.rings.fuller.unwrap().used_percent, 95.0);
}

fn month(used_percent: f64, resets_at: &str) -> LimitWindow {
    LimitWindow {
        kind: LimitKind::Month,
        used_percent,
        window_minutes: 43200,
        resets_at: Some(utc(resets_at)),
    }
}

#[test]
fn a_month_window_alone_is_the_only_bar_and_fills_the_week_ring() {
    let limits = vec![month(40.0, "2026-12-20T00:00:00Z")];
    let snapshot = snapshot(&[], &limits, "2026-11-30T12:00:00Z", 0);
    assert_eq!(plan_bars(&snapshot).len(), 1);
    assert_eq!(plan_bars(&snapshot)[0].kind, LimitKind::Month);
    assert_eq!(
        ring_shape(&snapshot.rings.week),
        Some((LimitKind::Month, 40.0))
    );
}

#[test]
fn the_week_ring_keeps_the_seven_day_window_over_a_month() {
    let limits = vec![
        seven_day(20.0, "2026-12-03T00:00:00Z"),
        month(80.0, "2026-12-20T00:00:00Z"),
    ];
    let snapshot = snapshot(&[], &limits, "2026-11-30T12:00:00Z", 0);
    assert_eq!(
        ring_shape(&snapshot.rings.week),
        Some((LimitKind::SevenDay, 20.0))
    );
}

#[test]
fn every_provider_with_windows_gets_a_group_while_the_rings_follow_the_choice() {
    type Row = (
        &'static [Provider],
        Provider,
        &'static [Provider],
        LimitKind,
    );
    let rows: [Row; 3] = [
        (
            &[Provider::Claude],
            Provider::Claude,
            &[Provider::Claude],
            LimitKind::FiveHour,
        ),
        (
            &[Provider::Codex, Provider::Claude],
            Provider::Claude,
            &[Provider::Claude, Provider::Codex],
            LimitKind::FiveHour,
        ),
        (
            &[Provider::Claude, Provider::Codex],
            Provider::Codex,
            &[Provider::Claude, Provider::Codex],
            LimitKind::Month,
        ),
    ];
    for (reporting, choice, expected_groups, expected_fuller) in rows {
        let by_provider: BTreeMap<Provider, Vec<LimitWindow>> = reporting
            .iter()
            .map(|provider| (*provider, provider_windows(*provider)))
            .collect();
        let limits = SnapshotLimits {
            by_provider: &by_provider,
            rings_from: Some(choice),
            ..SnapshotLimits::default()
        };
        let snapshot = snapshot_from(
            &[],
            limits,
            "2026-11-30T12:00:00Z",
            0,
            SpeedWindows::default(),
        );
        let groups: Vec<Provider> = snapshot
            .limit_groups
            .iter()
            .map(|group| group.provider)
            .collect();
        assert_eq!(groups, expected_groups, "{choice:?}");
        let claude = &snapshot.limit_groups[0];
        let claude_kinds: Vec<LimitKind> = claude.bars.iter().map(|bar| bar.kind.clone()).collect();
        assert_eq!(
            claude_kinds,
            [
                LimitKind::FiveHour,
                LimitKind::SevenDay,
                LimitKind::SevenDayModel("fable".to_string()),
            ]
        );
        assert_eq!(
            snapshot.rings.fuller.map(|ring| ring.kind),
            Some(expected_fuller),
            "{choice:?}"
        );
    }
}

fn provider_windows(provider: Provider) -> Vec<LimitWindow> {
    match provider {
        Provider::Codex => vec![month(40.0, "2026-12-20T00:00:00Z")],
        _ => fixture_windows(),
    }
}

#[test]
fn a_provider_group_carries_its_bars_and_its_problem() {
    type Row = (
        Vec<LimitWindow>,
        Option<&'static str>,
        Option<(usize, Option<&'static str>)>,
    );
    let rows: [Row; 4] = [
        (
            vec![five_hour(60.0, "2026-11-30T13:00:00Z")],
            None,
            Some((1, None)),
        ),
        (
            Vec::new(),
            Some("claude not found"),
            Some((0, Some("claude not found"))),
        ),
        (
            vec![five_hour(60.0, "2026-11-30T13:00:00Z")],
            Some("claude not found"),
            Some((1, Some("claude not found"))),
        ),
        (Vec::new(), None, None),
    ];
    for (windows, problem, expected) in rows {
        let mut by_provider = BTreeMap::new();
        by_provider.insert(Provider::Claude, windows);
        let mut problems = BTreeMap::new();
        if let Some(text) = problem {
            problems.insert(Provider::Claude, text.to_string());
        }
        let limits = SnapshotLimits {
            by_provider: &by_provider,
            problems: &problems,
            ..SnapshotLimits::default()
        };
        let snapshot = snapshot_from(
            &[],
            limits,
            "2026-11-30T12:00:00Z",
            0,
            SpeedWindows::default(),
        );
        let actual = snapshot
            .limit_groups
            .first()
            .map(|group| (group.bars.len(), group.problem.as_deref()));
        assert_eq!(actual, expected, "{problem:?}");
    }
}

#[test]
fn month_pools_are_plan_bars_and_the_fullest_one_takes_the_week_ring() {
    let pool = |name: &str, used_percent: f64| LimitWindow {
        kind: LimitKind::MonthPool(name.to_string()),
        ..five_hour(used_percent, "2026-12-15T00:00:00Z")
    };
    let limits = vec![pool("cursor", 16.0), pool("other", 73.0)];
    let snapshot = snapshot(&[], &limits, "2026-11-30T12:00:00Z", 0);
    let bars: Vec<(LimitKind, f64)> = plan_bars(&snapshot)
        .iter()
        .map(|bar| (bar.kind.clone(), bar.remaining_percent))
        .collect();
    assert_eq!(
        bars,
        [
            (LimitKind::MonthPool("cursor".to_string()), 84.0),
            (LimitKind::MonthPool("other".to_string()), 27.0),
        ]
    );
    assert_eq!(
        ring_shape(&snapshot.rings.week),
        Some((LimitKind::MonthPool("other".to_string()), 73.0))
    );
}
