use super::*;

fn read_row(provider: Provider, model: &str, cache_read: u64) -> LedgerRow {
    let tokens = usage(0, 0, cache_read, 0, 0);
    ledger_row(provider, model, tokens, tokens, 0.0, false)
}

#[test]
fn cache_savings_is_the_read_tokens_at_the_input_rate_minus_their_own_rate() {
    let report = stored_report(
        &PriceTable::embedded(),
        vec![read_row(Provider::Claude, OPUS, 2_000_000)],
    );
    assert!(
        within(
            report.cache_savings_usd,
            2_000_000.0 * (4.0 - 0.20) / 1_000_000.0
        ),
        "{}",
        report.cache_savings_usd
    );
}

#[test]
fn cache_savings_prices_each_model_at_its_own_rates() {
    let report = stored_report(
        &PriceTable::embedded(),
        vec![
            read_row(Provider::Claude, OPUS, 2_000_000),
            read_row(Provider::Claude, SONNET, 1_000_000),
        ],
    );
    assert!(
        within(
            report.cache_savings_usd,
            2_000_000.0 * (4.0 - 0.20) / 1_000_000.0 + 1_000_000.0 * (2.0 - 0.10) / 1_000_000.0
        ),
        "{}",
        report.cache_savings_usd
    );
}

#[test]
fn cache_savings_follows_the_override_price_of_a_model() {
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
    let report = stored_report(&prices, vec![read_row(Provider::OpenCode, QWEN, 3_000_000)]);
    assert!(
        within(
            report.cache_savings_usd,
            3_000_000.0 * (1.0 - 0.25) / 1_000_000.0
        ),
        "{}",
        report.cache_savings_usd
    );
}

#[test]
fn cache_savings_add_nothing_for_a_model_without_a_price() {
    let report = stored_report(
        &PriceTable::embedded(),
        vec![
            read_row(Provider::OpenCode, "glm-x", 5_000_000),
            read_row(Provider::Claude, OPUS, 2_000_000),
        ],
    );
    assert!(
        within(
            report.cache_savings_usd,
            2_000_000.0 * (4.0 - 0.20) / 1_000_000.0
        ),
        "{}",
        report.cache_savings_usd
    );
}

#[test]
fn cache_savings_is_zero_without_cache_reads() {
    let priced = stored_report(
        &PriceTable::embedded(),
        vec![ledger_row(
            Provider::Claude,
            OPUS,
            usage(1_000_000, 100_000, 0, 0, 0),
            usage(1_000_000, 100_000, 0, 0, 0),
            0.0,
            false,
        )],
    );
    assert!(
        within(priced.cache_savings_usd, 0.0),
        "{}",
        priced.cache_savings_usd
    );
}

fn reported_read_row(model: &str, cache_read: u64) -> LedgerRow {
    ledger_row(
        Provider::OpenCode,
        model,
        usage(1_000_000, 0, cache_read, 0, 0),
        TokenUsage::default(),
        1.5,
        false,
    )
}

#[test]
fn cache_savings_count_reads_the_agent_priced_when_the_model_has_a_price() {
    let report = stored_report(
        &PriceTable::embedded(),
        vec![reported_read_row(OPUS, 1_000_000)],
    );
    assert!(
        within(
            report.cache_savings_usd,
            1_000_000.0 * (4.0 - 0.20) / 1_000_000.0
        ),
        "{}",
        report.cache_savings_usd
    );
    assert!(within(report.usd, 1.5), "{}", report.usd);
}

#[test]
fn cache_savings_of_agent_priced_reads_follow_a_routed_override() {
    let mut prices = PriceTable::embedded();
    prices.set_price_settings(
        BTreeMap::from([(
            format!("gateway/{QWEN}"),
            ModelPrice {
                input: 1.0,
                cache_read: Some(0.25),
                ..ModelPrice::default()
            }
            .into(),
        )])
        .into(),
    );
    let report = stored_report(&prices, vec![reported_read_row(QWEN, 2_000_000)]);
    assert!(
        within(
            report.cache_savings_usd,
            2_000_000.0 * (1.0 - 0.25) / 1_000_000.0
        ),
        "{}",
        report.cache_savings_usd
    );
}

#[test]
fn cache_savings_of_agent_priced_reads_stay_zero_without_a_price() {
    let report = stored_report(
        &PriceTable::embedded(),
        vec![reported_read_row("glm-x", 1_000_000)],
    );
    assert!(
        within(report.cache_savings_usd, 0.0),
        "{}",
        report.cache_savings_usd
    );
}
