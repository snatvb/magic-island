use super::*;

#[test]
fn a_model_ring_renders_its_kind_and_usage() {
    let mut snapshot = empty_snapshot();
    snapshot.rings.fuller = Some(LimitRing {
        kind: LimitKind::SevenDayModel("opus".to_string()),
        used_percent: 82.5,
        time_left_percent: 100.0,
    });
    assert!(
        dump_as(&snapshot, LimitRingMode::Fuller, OuterRing::FiveHour)
            .contains("ring seven-day:opus used=82.5\n")
    );
}

#[test]
fn both_mode_prints_the_outer_and_the_inner_side() {
    let mut snapshot = empty_snapshot();
    snapshot.rings = LimitRings {
        five_hour: Some(LimitRing {
            kind: LimitKind::FiveHour,
            used_percent: 60.0,
            time_left_percent: 100.0,
        }),
        week: Some(LimitRing {
            kind: LimitKind::SevenDay,
            used_percent: 20.0,
            time_left_percent: 100.0,
        }),
        fuller: Some(LimitRing {
            kind: LimitKind::FiveHour,
            used_percent: 60.0,
            time_left_percent: 100.0,
        }),
    };
    assert!(dump(&snapshot).contains("ring outer=five-hour used=60.0 inner=seven-day used=20.0\n"));
    assert!(
        dump_as(&snapshot, LimitRingMode::Both, OuterRing::Week)
            .contains("ring outer=seven-day used=20.0 inner=five-hour used=60.0\n")
    );
}

#[test]
fn both_mode_prints_a_dash_for_the_unknown_side() {
    let mut snapshot = empty_snapshot();
    snapshot.rings.five_hour = Some(LimitRing {
        kind: LimitKind::FiveHour,
        used_percent: 60.0,
        time_left_percent: 100.0,
    });
    snapshot.rings.fuller = Some(LimitRing {
        kind: LimitKind::FiveHour,
        used_percent: 60.0,
        time_left_percent: 100.0,
    });
    assert!(
        dump(&snapshot).contains("ring outer=five-hour used=60.0 inner=-\n"),
        "{}",
        dump(&snapshot)
    );
}

#[test]
fn a_single_mode_prints_only_its_own_window() {
    let mut snapshot = empty_snapshot();
    snapshot.rings = LimitRings {
        five_hour: Some(LimitRing {
            kind: LimitKind::FiveHour,
            used_percent: 60.0,
            time_left_percent: 100.0,
        }),
        week: Some(LimitRing {
            kind: LimitKind::SevenDay,
            used_percent: 20.0,
            time_left_percent: 100.0,
        }),
        fuller: Some(LimitRing {
            kind: LimitKind::FiveHour,
            used_percent: 60.0,
            time_left_percent: 100.0,
        }),
    };
    assert!(
        dump_as(&snapshot, LimitRingMode::FiveHour, OuterRing::Week)
            .contains("ring five-hour used=60.0\n")
    );
    let week_line = dump_as(&snapshot, LimitRingMode::Week, OuterRing::FiveHour);
    assert!(
        week_line.contains("ring seven-day used=20.0\n"),
        "{week_line}"
    );
    assert!(!week_line.contains("five-hour"), "{week_line}");
}

#[test]
fn off_mode_prints_a_plain_dash_even_with_windows_known() {
    let mut snapshot = empty_snapshot();
    snapshot.rings.five_hour = Some(LimitRing {
        kind: LimitKind::FiveHour,
        used_percent: 60.0,
        time_left_percent: 100.0,
    });
    snapshot.rings.week = Some(LimitRing {
        kind: LimitKind::SevenDay,
        used_percent: 20.0,
        time_left_percent: 100.0,
    });
    assert!(
        dump_as(&snapshot, LimitRingMode::Off, OuterRing::FiveHour).contains("ring -\n"),
        "{}",
        dump_as(&snapshot, LimitRingMode::Off, OuterRing::FiveHour)
    );
}
