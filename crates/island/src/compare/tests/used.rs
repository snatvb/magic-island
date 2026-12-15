use super::*;

#[test]
fn used_and_used_recently_are_ordered_by_cost_desc_then_id() {
    let prices = compare_prices();
    let buckets = day(vec![
        row(HAIKU, usage(1_000_000, 0, 0, 0, 0), false, Speed::Standard),
        row(OPUS, usage(1_000_000, 0, 0, 0, 0), false, Speed::Standard),
        row(SONNET, usage(1_000_000, 0, 0, 0, 0), false, Speed::Standard),
    ]);
    let report = compare_report(
        day(vec![
            row(HAIKU, usage(1_000_000, 0, 0, 0, 0), false, Speed::Standard),
            row(OPUS, usage(1_000_000, 0, 0, 0, 0), false, Speed::Standard),
            row(SONNET, usage(1_000_000, 0, 0, 0, 0), false, Speed::Standard),
        ]),
        &prices,
        &query(UsagePeriod::Days7, None, &[]),
        &[],
        &tz(0),
    );
    let used: Vec<&str> = report.used.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(used, ["opus", "sonnet", "haiku"]);
    assert_eq!(
        used_recently(&buckets, &prices),
        ["opus", "sonnet", "haiku"]
    );
}

#[test]
fn group_members_share_one_used_row() {
    let mut prices = compare_prices();
    prices.set_price_settings(PriceSettings {
        prices: std::collections::BTreeMap::from([(
            "local".to_string(),
            ModelPrice {
                input: 1.0,
                ..ModelPrice::default()
            }
            .into(),
        )]),
        groups: std::collections::BTreeMap::from([(
            "local".to_string(),
            vec![OPUS.to_string(), SONNET.to_string()],
        )]),
    });
    let report = compare_report(
        day(vec![
            row(OPUS, usage(1_000_000, 0, 0, 0, 0), false, Speed::Standard),
            row(SONNET, usage(1_000_000, 0, 0, 0, 0), false, Speed::Standard),
        ]),
        &prices,
        &query(UsagePeriod::Days7, None, &[]),
        &[],
        &tz(0),
    );
    let used: Vec<(&str, f64)> = report
        .used
        .iter()
        .map(|(id, usd)| (id.as_str(), *usd))
        .collect();
    assert_eq!(used, vec![("local", 2.0)], "{used:?}");
    assert_eq!(
        used_recently(
            &day(vec![
                row(OPUS, usage(1_000_000, 0, 0, 0, 0), false, Speed::Standard),
                row(SONNET, usage(1_000_000, 0, 0, 0, 0), false, Speed::Standard),
            ]),
            &prices
        ),
        vec!["local".to_string()]
    );
}

#[test]
fn a_group_name_in_compare_counts_its_variants() {
    let mut prices = compare_prices();
    prices.set_price_settings(PriceSettings {
        groups: std::collections::BTreeMap::from([(
            "local".to_string(),
            vec![OPUS.to_string(), SONNET.to_string()],
        )]),
        ..Default::default()
    });
    let report = compare_report(
        day(vec![row(
            OPUS,
            usage(1_000_000, 0, 0, 0, 0),
            false,
            Speed::Standard,
        )]),
        &prices,
        &query(UsagePeriod::Days7, None, &["local"]),
        &[],
        &tz(0),
    );
    assert_eq!(report.models[0].variants, 2);
}

#[test]
fn a_row_without_tokens_is_not_used_recently() {
    let prices = compare_prices();
    let buckets = day(vec![
        row(HAIKU, usage(0, 0, 0, 0, 0), false, Speed::Standard),
        row(OPUS, usage(1_000_000, 0, 0, 0, 0), false, Speed::Standard),
    ]);
    assert_eq!(used_recently(&buckets, &prices), ["opus"]);
}
