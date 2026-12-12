use super::*;

#[test]
fn the_hourly_points_land_in_their_local_clock_hour() {
    let sessions = hourly_sessions();
    let report = hour_report(&sessions, holding("2026-12-01T00:00:00Z", true));
    assert_eq!(report.points.len(), 24);
    assert!(report.complete);
    assert_eq!(report.points[0].start, utc("2026-12-01T13:00:00Z"));
    assert_eq!(report.points[23].start, utc("2026-12-02T12:00:00Z"));
    for pair in report.points.windows(2) {
        assert_eq!(pair[1].start - pair[0].start, TimeDelta::hours(1));
    }
    assert!(report.points.iter().all(|point| point.providers.is_some()));
    assert!(within(
        provider_usd(point_at(&report, "2026-12-01T13:00:00Z"), Provider::Claude),
        4.0
    ));
    assert!(within(
        provider_usd(point_at(&report, "2026-12-02T11:00:00Z"), Provider::Claude),
        1.0
    ));
    assert!(within(
        provider_usd(
            point_at(&report, "2026-12-02T11:00:00Z"),
            Provider::OpenCode
        ),
        0.0123
    ));
    assert!(within(
        provider_usd(point_at(&report, "2026-12-02T12:00:00Z"), Provider::Claude),
        2.0
    ));
    assert!(
        point_at(&report, "2026-12-02T10:00:00Z")
            .providers
            .as_ref()
            .is_some_and(Vec::is_empty),
        "an empty hour is a known zero, not a gap"
    );
    assert!(within(report.usd, 7.0123), "{}", report.usd);
    assert_eq!(report.processed_tokens, 7 * 1_000_000 + 1_500);
}

#[test]
fn hours_the_memory_does_not_reach_back_to_are_unknown_and_the_current_hour_stays_partial() {
    let sessions = hourly_sessions();
    let reached = hour_report(&sessions, holding("2026-12-01T12:00:00Z", true));
    assert!(reached.complete);
    assert!(reached.points.iter().all(|point| point.providers.is_some()));
    let short = hour_report(&sessions, holding("2026-12-02T12:10:00Z", true));
    assert!(!short.complete);
    assert!(
        short.points[..23]
            .iter()
            .all(|point| point.providers.is_none())
    );
    assert_eq!(
        provider_usd(&short.points[23], Provider::Claude),
        2.0,
        "the current hour is computed from memory even though memory starts inside it"
    );
    let broken = hour_report(&sessions, holding("2026-11-30T00:00:00Z", false));
    assert!(!broken.complete);
    assert!(
        broken.points[..23]
            .iter()
            .all(|point| point.providers.is_none())
    );
    assert!(broken.points[23].providers.is_some());
}

#[test]
fn the_hour_labels_of_a_report_are_written_in_the_zone_of_its_buckets() {
    let east = tz(3);
    let report = usage_report(
        std::iter::empty::<&Session>(),
        &empty_ledger(&flat_prices()),
        &flat_prices(),
        holding("2026-12-03T00:00:00Z", true),
        UsagePeriod::Hours24,
        utc("2026-12-04T10:30:00Z"),
        &east,
    );
    let last = report.points.last().expect("a last point");
    assert_eq!(last.start, utc("2026-12-04T10:00:00Z"));
    assert_eq!(
        last.start_local,
        naive(2026, 12, 4).and_hms_opt(13, 0, 0).expect("an hour")
    );
}

#[test]
fn the_hourly_points_survive_a_spring_forward_day() {
    let seasonal = Seasonal::new("2026-03-28T22:00:00", 2, 3);
    let mut session = Session::new(Provider::Claude, "dst".to_string());
    let mut session_script = Script::default();
    claude(
        &mut session,
        &mut session_script,
        utc("2026-03-28T21:30:00Z"),
        "m1",
        OPUS,
        1,
    );
    claude(
        &mut session,
        &mut session_script,
        utc("2026-03-28T22:30:00Z"),
        "m2",
        OPUS,
        2,
    );
    claude(
        &mut session,
        &mut session_script,
        utc("2026-03-29T03:15:00Z"),
        "m3",
        OPUS,
        3,
    );
    let report = usage_report(
        [&session].into_iter(),
        &empty_ledger(&flat_prices()),
        &flat_prices(),
        holding("2026-03-28T00:00:00Z", true),
        UsagePeriod::Hours24,
        utc("2026-03-29T03:30:00Z"),
        &seasonal,
    );
    assert_eq!(report.points.len(), 24);
    assert!(report.complete);
    assert!(report.points.iter().all(|point| point.providers.is_some()));
    for pair in report.points.windows(2) {
        assert!(pair[1].start >= pair[0].start);
    }
    assert!(
        report
            .points
            .windows(2)
            .any(|pair| pair[0].start == pair[1].start),
        "the skipped local hour becomes a zero-length point at the next real instant"
    );
    assert!(within(
        provider_usd(point_at(&report, "2026-03-28T21:00:00Z"), Provider::Claude),
        1.0
    ));
    let at_jump: f64 = report
        .points
        .iter()
        .filter(|point| point.start == utc("2026-03-28T22:00:00Z"))
        .flat_map(|point| point.providers.iter().flatten())
        .map(|used| used.usd)
        .sum();
    assert!(within(at_jump, 2.0), "{at_jump}");
    assert_eq!(report.points[23].start, utc("2026-03-29T03:00:00Z"));
    assert!(within(
        report.points[23]
            .providers
            .as_ref()
            .expect("the current hour is known")
            .iter()
            .map(|used| used.usd)
            .sum::<f64>(),
        3.0
    ));
    assert!(within(report.usd, 6.0));
}
