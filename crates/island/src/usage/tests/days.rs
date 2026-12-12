use super::*;

#[test]
fn day_points_use_stored_ledger_days_and_the_memory_for_the_rest() {
    let mut claude_session = Session::new(Provider::Claude, "s".to_string());
    let mut claude_session_script = Script::default();
    claude(
        &mut claude_session,
        &mut claude_session_script,
        utc("2026-12-01T10:00:00Z"),
        "m1",
        OPUS,
        2,
    );
    claude(
        &mut claude_session,
        &mut claude_session_script,
        utc("2026-12-02T10:00:00Z"),
        "m2",
        OPUS,
        3,
    );
    let mut ledger = empty_ledger(&flat_prices());
    store_empty_days(&mut ledger, naive(2026, 11, 26), naive(2026, 11, 30));
    stored_day(
        &mut ledger,
        naive(2026, 11, 29),
        vec![ledger_row(
            Provider::Claude,
            OPUS,
            usage(5_000_000, 0, 0, 0, 0),
            usage(5_000_000, 0, 0, 0, 0),
            0.0,
            false,
        )],
    );
    let report = usage_report(
        [&claude_session].into_iter(),
        &ledger,
        &flat_prices(),
        holding("2026-12-01T00:00:00Z", true),
        UsagePeriod::Days7,
        utc("2026-12-02T12:00:00Z"),
        &tz(0),
    );
    assert!(report.complete);
    assert_eq!(report.points.len(), 7);
    assert!(report.points.iter().all(|point| point.providers.is_some()));
    assert!(within(
        provider_usd(point_at(&report, "2026-11-29T00:00:00Z"), Provider::Claude),
        5.0
    ));
    assert!(within(
        provider_usd(point_at(&report, "2026-12-01T00:00:00Z"), Provider::Claude),
        2.0
    ));
    assert!(within(
        provider_usd(point_at(&report, "2026-12-02T00:00:00Z"), Provider::Claude),
        3.0
    ));
    assert!(within(report.usd, 10.0));
}

#[test]
fn a_missing_day_is_unknown_and_makes_the_report_incomplete() {
    let now = utc("2026-12-02T12:00:00Z");
    let daily = daily_session(&mut Script::default(), now, 30);
    let report = usage_report(
        [&daily].into_iter(),
        &empty_ledger(&flat_prices()),
        &flat_prices(),
        holding("2026-11-27T00:00:00Z", true),
        UsagePeriod::Days30,
        now,
        &tz(0),
    );
    assert_eq!(report.points.len(), 30);
    assert!(!report.complete);
    assert_eq!(
        report
            .points
            .iter()
            .filter(|point| point.providers.is_none())
            .count(),
        24
    );
    assert!(within(report.usd, 6.0), "{}", report.usd);
    let mut ledger = empty_ledger(&flat_prices());
    store_empty_days(&mut ledger, naive(2026, 11, 3), naive(2026, 11, 26));
    let filled = usage_report(
        [&daily].into_iter(),
        &ledger,
        &flat_prices(),
        holding("2026-11-27T00:00:00Z", true),
        UsagePeriod::Days30,
        now,
        &tz(0),
    );
    assert!(filled.complete);
    assert!(filled.points.iter().all(|point| point.providers.is_some()));
    assert!(within(filled.usd, 6.0), "{}", filled.usd);
}

#[test]
fn the_thirty_day_report_totals_what_the_island_month_computes() {
    let now = utc("2026-12-02T18:00:00Z");
    let mut daily_script = Script::default();
    let mut daily = daily_session(&mut daily_script, now, 30);
    for offset in 30..32 {
        let date = add_days(now.date_naive(), -offset);
        let noon = day_bounds(date, &tz(0)).0 + TimeDelta::hours(12);
        claude(
            &mut daily,
            &mut daily_script,
            noon,
            &format!("msg_old_{offset}"),
            OPUS,
            50,
        );
    }
    let ledger = empty_ledger(&flat_prices());
    let memory = Memory {
        since: day_bounds(add_days(now.date_naive(), -(LEDGER_MONTH_DAYS - 1)), &tz(0)).0,
        whole: true,
    };
    let report = usage_report(
        [&daily].into_iter(),
        &ledger,
        &flat_prices(),
        memory,
        UsagePeriod::Days30,
        now,
        &tz(0),
    );
    let snapshot = build_snapshot(
        [&daily].iter().copied(),
        SnapshotInput {
            links: &[],
            prices: &flat_prices(),
            limits: SnapshotLimits::default(),
            now,
            tz: &tz(0),
            windows: SpeedWindows::default(),
            period: Period::default(),
            ledger: Some(&ledger),
            memory,
            cache_reads: CacheReads::default(),
        },
    );
    let month = snapshot
        .month_usd
        .expect("the memory holds the whole window");
    assert!(report.complete);
    assert!(within(report.usd, month), "{} vs {month}", report.usd);
    assert!(within(month, 30.0), "days outside the window must stay out");
    assert_eq!(report.processed_tokens, 30 * 1_000_000);
}
