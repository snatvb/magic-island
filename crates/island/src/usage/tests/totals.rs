use super::*;

#[test]
fn cost_by_type_adds_up_to_the_total_in_every_pricing_case() {
    let mut prices = PriceTable::embedded();
    prices.set_price_settings(
        BTreeMap::from([(
            QWEN.to_string(),
            ModelPrice {
                input: 1.0,
                output: 2.0,
                cache_read: Some(0.25),
                cache_write_5m: Some(0.5),
                cache_write_1h: Some(1.0),
                long_context: None,
            }
            .into(),
        )])
        .into(),
    );
    let mut ledger = empty_ledger(&prices);
    store_empty_days(&mut ledger, naive(2026, 11, 26), naive(2026, 11, 30));
    stored_day(
        &mut ledger,
        naive(2026, 12, 1),
        vec![
            ledger_row(
                Provider::OpenCode,
                QWEN,
                usage(1_000_000, 200_000, 3_000_000, 100_000, 50_000),
                usage(1_000_000, 200_000, 3_000_000, 100_000, 50_000),
                0.0,
                false,
            ),
            ledger_row(
                Provider::OpenCode,
                QWEN,
                usage(2_000_000, 400_000, 0, 0, 0),
                usage(2_000_000, 400_000, 0, 0, 0),
                3.0,
                false,
            ),
            ledger_row(
                Provider::Claude,
                OPUS,
                usage(1_000_000, 100_000, 2_000_000, 10_000, 20_000),
                usage(1_000_000, 100_000, 2_000_000, 10_000, 20_000),
                0.0,
                false,
            ),
            ledger_row(
                Provider::Claude,
                HAIKU,
                usage(200_000, 10_000, 0, 0, 0),
                usage(200_000, 10_000, 0, 0, 0),
                0.0,
                true,
            ),
            ledger_row(
                Provider::OpenCode,
                "glm-x",
                usage(3_000, 900, 0, 0, 0),
                TokenUsage::default(),
                0.03,
                false,
            ),
            ledger_row(
                Provider::Claude,
                OPUS,
                usage(2_000_000, 0, 0, 0, 0),
                usage(1_000_000, 0, 0, 0, 0),
                1.5,
                false,
            ),
        ],
    );
    let report = usage_report(
        std::iter::empty::<&Session>(),
        &ledger,
        &prices,
        holding("2026-12-02T00:00:00Z", true),
        UsagePeriod::Days7,
        utc("2026-12-02T12:00:00Z"),
        &tz(0),
    );
    assert!(within(report.usd, 17.315), "{}", report.usd);
    assert!(within(report.cost_by_type.input, 11.1));
    assert!(within(report.cost_by_type.output, 3.225));
    assert!(within(report.cost_by_type.cache_write, 0.31));
    assert!(within(report.cost_by_type.cache_read, 1.15));
    assert!(
        within(report.cost_by_type.agent_reported, 1.53),
        "the agent price of an overridden row must stay out of the split: {}",
        report.cost_by_type.agent_reported
    );
    let split: f64 = report.cost_by_type.input
        + report.cost_by_type.output
        + report.cost_by_type.cache_write
        + report.cost_by_type.cache_read
        + report.cost_by_type.agent_reported;
    assert!(
        within(split, report.usd),
        "cost by type must add up to the total: {split} vs {}",
        report.usd
    );
    assert_eq!(report.tokens.input, 6_203_000);
    assert_eq!(report.tokens.output, 710_900);
    assert_eq!(report.tokens.cache_write, 180_000);
    assert_eq!(report.tokens.cache_read, 5_000_000);
    assert_eq!(report.processed_tokens, 12_093_900);
}

#[test]
fn every_token_total_counts_processed_tokens_with_cache_reads() {
    let claude_tokens = usage(1_000, 200, 50_000, 300, 400);
    let opencode_tokens = usage(2_000, 100, 7_000, 0, 0);
    let report = stored_report(
        &PriceTable::embedded(),
        vec![
            ledger_row(
                Provider::Claude,
                OPUS,
                claude_tokens,
                claude_tokens,
                0.0,
                false,
            ),
            ledger_row(
                Provider::OpenCode,
                "glm-x",
                opencode_tokens,
                TokenUsage::default(),
                0.5,
                false,
            ),
        ],
    );
    let claude = 1_000 + 200 + 50_000 + 300 + 400;
    let opencode = 2_000 + 100 + 7_000;
    assert_eq!(report.processed_tokens, claude + opencode);
    let providers: Vec<(Provider, u64)> = report
        .providers
        .iter()
        .map(|share| (share.provider, share.processed_tokens))
        .collect();
    assert!(
        providers.contains(&(Provider::Claude, claude)),
        "{providers:?}"
    );
    assert!(
        providers.contains(&(Provider::OpenCode, opencode)),
        "{providers:?}"
    );
    let models: Vec<(&str, u64)> = report
        .models
        .iter()
        .map(|share| (share.label.as_str(), share.processed_tokens))
        .collect();
    assert!(models.contains(&("opus", claude)), "{models:?}");
    assert!(models.contains(&("glm-x", opencode)), "{models:?}");
    let stored_day: Vec<u64> = report
        .breakdown
        .iter()
        .map(|day| day.processed_tokens)
        .filter(|tokens| *tokens > 0)
        .collect();
    assert_eq!(stored_day, [claude + opencode]);
    let charted: u64 = report
        .points
        .iter()
        .filter_map(|point| point.providers.as_ref())
        .flatten()
        .map(|usage| usage.processed_tokens)
        .sum();
    assert_eq!(charted, claude + opencode);
}
