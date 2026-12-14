use super::*;

fn input_row(provider: Provider, model: &str) -> LedgerRow {
    let tokens = usage(1_000, 0, 0, 0, 0);
    ledger_row(provider, model, tokens, tokens, 0.0, false)
}

#[test]
fn the_model_breakdown_labels_by_family_per_agent() {
    let report = stored_report(
        &flat_prices(),
        vec![
            input_row(Provider::Claude, OPUS),
            input_row(Provider::Claude, "claude-opus-5"),
            input_row(Provider::Claude, QWEN),
            input_row(Provider::OpenCode, QWEN),
            input_row(Provider::Claude, OPUS),
        ],
    );
    let mut rows: Vec<(Provider, &str)> = report
        .models
        .iter()
        .map(|share| (share.provider, share.label.as_str()))
        .collect();
    rows.sort();
    assert_eq!(
        rows,
        [
            (Provider::Claude, "opus"),
            (Provider::Claude, QWEN),
            (Provider::OpenCode, QWEN),
        ]
    );
}

#[test]
fn models_and_providers_order_by_money_and_their_shares_add_up_to_a_hundred_percent() {
    let mut claude_session = Session::new(Provider::Claude, "s".to_string());
    let mut claude_session_script = Script::default();
    claude(
        &mut claude_session,
        &mut claude_session_script,
        utc("2026-12-02T10:00:00Z"),
        "m1",
        OPUS,
        6,
    );
    claude(
        &mut claude_session,
        &mut claude_session_script,
        utc("2026-12-02T10:30:00Z"),
        "m2",
        HAIKU,
        3,
    );
    claude(
        &mut claude_session,
        &mut claude_session_script,
        utc("2026-12-02T11:00:00Z"),
        "m3",
        SONNET,
        1,
    );
    let mut oc = Session::new(Provider::OpenCode, "oc".to_string());
    opencode(
        &mut oc,
        utc("2026-12-02T11:30:00Z"),
        "omsg_1",
        "gateway/qwen3.8-flash-next",
        usage(1_000_000, 0, 0, 0, 0),
        2.0,
    );
    let report = usage_report(
        [&claude_session, &oc].into_iter(),
        &empty_ledger(&flat_prices()),
        &flat_prices(),
        holding("2026-11-26T00:00:00Z", true),
        UsagePeriod::Days7,
        utc("2026-12-02T12:00:00Z"),
        &tz(0),
    );
    assert!(report.complete);
    let labels: Vec<&str> = report
        .models
        .iter()
        .map(|share| share.label.as_str())
        .collect();
    assert_eq!(labels, ["opus", "haiku", "qwen3.8-flash-next", "sonnet"]);
    assert!(
        report
            .models
            .windows(2)
            .all(|pair| pair[0].usd >= pair[1].usd)
    );
    assert_eq!(report.models[0].provider, Provider::Claude);
    assert_eq!(report.models[2].provider, Provider::OpenCode);
    let model_percent: f64 = report.models.iter().map(|share| share.share_percent).sum();
    assert!(within(model_percent, 100.0), "{model_percent}");
    let provider_percent: f64 = report
        .providers
        .iter()
        .map(|share| share.share_percent)
        .sum();
    assert!(within(provider_percent, 100.0), "{provider_percent}");
    let provider_usd: f64 = report.providers.iter().map(|share| share.usd).sum();
    assert!(within(provider_usd, report.usd));
    assert_eq!(report.providers[0].provider, Provider::Claude);
    assert!(within(report.providers[0].usd, 10.0));
    assert_eq!(report.providers[1].processed_tokens, 1_000_000);
}

#[test]
fn the_breakdown_lists_known_points_newest_first_without_the_unknown_ones() {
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
    assert_eq!(report.breakdown.len(), 6);
    assert_eq!(
        report.breakdown[0].start,
        day_bounds(naive(2026, 12, 2), &tz(0)).0
    );
    assert!(
        report
            .breakdown
            .windows(2)
            .all(|pair| pair[0].start > pair[1].start)
    );
    assert!(within(report.breakdown[0].usd, 1.0));
    let point_usd: f64 = report
        .points
        .iter()
        .filter_map(|point| point.providers.as_ref())
        .map(|providers| providers.iter().map(|used| used.usd).sum::<f64>())
        .sum();
    let bucket_usd: f64 = report.breakdown.iter().map(|bucket| bucket.usd).sum();
    assert!(within(bucket_usd, point_usd));
}

#[test]
fn the_day_labels_of_a_report_are_written_in_the_zone_of_its_buckets() {
    let east = tz(3);
    let report = usage_report(
        std::iter::empty::<&Session>(),
        &empty_ledger(&flat_prices()),
        &flat_prices(),
        holding("2026-11-27T00:00:00Z", true),
        UsagePeriod::Days7,
        utc("2026-12-04T10:30:00Z"),
        &east,
    );
    assert!(report.complete);
    let last = report.points.last().expect("a last point");
    assert_eq!(last.start, utc("2026-12-03T21:00:00Z"));
    assert_eq!(
        last.start_local,
        naive(2026, 12, 4).and_hms_opt(0, 0, 0).expect("midnight")
    );
    let newest = report.breakdown.first().expect("a newest day");
    assert_eq!(
        newest.start_local,
        naive(2026, 12, 4).and_hms_opt(0, 0, 0).expect("midnight")
    );
}

#[test]
fn a_group_member_is_not_zero_in_the_breakdown() {
    let mut prices = flat_prices();
    prices.set_price_settings(PriceSettings {
        prices: std::collections::BTreeMap::from([(
            "local".to_string(),
            ModelPrice {
                input: 2.0,
                ..ModelPrice::default()
            }
            .into(),
        )]),
        groups: std::collections::BTreeMap::from([("local".to_string(), vec![OPUS.to_string()])]),
    });
    let report = stored_report(&prices, vec![input_row(Provider::Claude, OPUS)]);
    assert!(within(report.usd, 0.002), "{}", report.usd);
    assert_eq!(report.models[0].label, "local");
}
