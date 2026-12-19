use super::*;

fn two_model_prices() -> PriceTable {
    PriceTable::from_json(
        r#"{"models":{
            "claude-opus-5-5":{"input":1.0,"output":2.0,"cache_read":0.1,"cache_write_5m":1.25,"cache_write_1h":2.0},
            "claude-sonnet-5-5":{"input":3.0,"output":15.0,"cache_read":0.3,"cache_write_5m":3.75,"cache_write_1h":6.0}
        },"families":{"opus":"claude-opus-5-5","sonnet":"claude-sonnet-5-5"}}"#,
    )
    .expect("valid price table")
}

fn table_row(model: &str, tokens: TokenUsage) -> LedgerRow {
    ledger_row(Provider::Claude, model, tokens, tokens, 0.0, false)
}

fn cost(input: f64, output: f64, cache_write: f64, cache_read: f64, agent: f64) -> CostByType {
    CostByType {
        input,
        output,
        cache_write,
        cache_read,
        agent_reported: agent,
    }
}

fn tokens(input: u64, output: u64, cache_write: u64, cache_read: u64) -> TokenTotals {
    TokenTotals {
        input,
        output,
        cache_write,
        cache_read,
    }
}

fn close(actual: f64, expected: f64) -> bool {
    (actual - expected).abs() <= 1e-9 * expected.abs().max(1.0)
}

fn assert_cost(actual: CostByType, expected: CostByType) {
    let pairs = [
        (actual.input, expected.input),
        (actual.output, expected.output),
        (actual.cache_write, expected.cache_write),
        (actual.cache_read, expected.cache_read),
        (actual.agent_reported, expected.agent_reported),
    ];
    assert!(
        pairs.iter().all(|(got, want)| close(*got, *want)),
        "{actual:?} vs {expected:?}"
    );
}

fn summed<'a>(splits: impl Iterator<Item = &'a TypeSplit>) -> TypeSplit {
    let mut total = TypeSplit::default();
    for split in splits {
        total.add(split);
    }
    total
}

fn assert_splits_add_up_to_the_report(report: &UsageReport) {
    let models = summed(report.models.iter().map(|model| &model.split));
    assert_cost(models.cost, report.cost_by_type);
    assert_eq!(models.tokens, report.tokens);
    assert!(report.complete);
    let buckets = summed(report.breakdown.iter().map(|bucket| &bucket.split));
    assert_cost(buckets.cost, report.cost_by_type);
    assert_eq!(buckets.tokens, report.tokens);
}

fn model<'r>(report: &'r UsageReport, prices: &PriceTable, model_id: &str) -> &'r ModelShare {
    let label = model_label(prices, model_id);
    report
        .models
        .iter()
        .find(|share| share.label == label)
        .expect("a model with that label")
}

fn bucket<'r>(report: &'r UsageReport, start: &str) -> &'r TimeShare {
    report
        .breakdown
        .iter()
        .find(|share| share.start == utc(start))
        .expect("a bucket at that start")
}

fn split_cost_total(split: &TypeSplit) -> f64 {
    split.cost.input
        + split.cost.output
        + split.cost.cache_write
        + split.cost.cache_read
        + split.cost.agent_reported
}

#[test]
fn each_model_and_day_carries_its_own_cost_and_tokens_by_type() {
    let prices = two_model_prices();
    let mut ledger = empty_ledger(&prices);
    store_empty_days(&mut ledger, naive(2026, 11, 26), naive(2026, 11, 29));
    stored_day(
        &mut ledger,
        naive(2026, 11, 30),
        vec![
            table_row(OPUS, usage(1_000_000, 0, 0, 0, 0)),
            table_row(SONNET, usage(0, 0, 5_000_000, 0, 500_000)),
        ],
    );
    stored_day(
        &mut ledger,
        naive(2026, 12, 1),
        vec![
            table_row(
                OPUS,
                usage(2_000_000, 1_000_000, 10_000_000, 400_000, 500_000),
            ),
            table_row(SONNET, usage(1_000_000, 200_000, 0, 1_000_000, 0)),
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
    let opus = model(&report, &prices, OPUS).split;
    assert_cost(opus.cost, cost(3.0, 2.0, 1.5, 1.0, 0.0));
    assert_eq!(
        opus.tokens,
        tokens(3_000_000, 1_000_000, 900_000, 10_000_000)
    );
    let sonnet = model(&report, &prices, SONNET).split;
    assert_cost(sonnet.cost, cost(3.0, 3.0, 6.75, 1.5, 0.0));
    assert_eq!(
        sonnet.tokens,
        tokens(1_000_000, 200_000, 1_500_000, 5_000_000)
    );
    let first = bucket(&report, "2026-12-01T00:00:00Z").split;
    assert_cost(first.cost, cost(5.0, 5.0, 5.25, 1.0, 0.0));
    assert_eq!(
        first.tokens,
        tokens(3_000_000, 1_200_000, 1_900_000, 10_000_000)
    );
    let second = bucket(&report, "2026-11-30T00:00:00Z").split;
    assert_cost(second.cost, cost(1.0, 0.0, 3.0, 1.5, 0.0));
    assert_eq!(second.tokens, tokens(1_000_000, 0, 500_000, 5_000_000));
    assert_eq!(
        bucket(&report, "2026-11-29T00:00:00Z").split,
        TypeSplit::default()
    );
    assert_splits_add_up_to_the_report(&report);
    for share in &report.models {
        assert!(close(split_cost_total(&share.split), share.usd));
    }
}

#[test]
fn a_user_priced_model_splits_all_its_tokens_and_drops_the_agent_price() {
    let mut prices = PriceTable::embedded();
    prices.set_price_settings(PriceSettings::from(BTreeMap::from([(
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
    )])));
    let report = stored_report(
        &prices,
        vec![
            ledger_row(
                Provider::OpenCode,
                QWEN,
                usage(1_000_000, 200_000, 3_000_000, 100_000, 50_000),
                usage(500_000, 0, 0, 0, 0),
                3.0,
                false,
            ),
            ledger_row(
                Provider::OpenCode,
                "glm-x",
                usage(3_000, 900, 0, 0, 0),
                TokenUsage::default(),
                0.03,
                false,
            ),
        ],
    );
    let qwen = model(&report, &prices, QWEN);
    assert_cost(qwen.split.cost, cost(1.0, 0.4, 0.1, 0.75, 0.0));
    assert_eq!(
        qwen.split.tokens,
        tokens(1_000_000, 200_000, 150_000, 3_000_000)
    );
    assert!(close(split_cost_total(&qwen.split), qwen.usd));
    let agent = model(&report, &prices, "glm-x").split;
    assert_cost(agent.cost, cost(0.0, 0.0, 0.0, 0.0, 0.03));
    assert_eq!(agent.tokens, tokens(3_000, 900, 0, 0));
    let day = bucket(&report, "2026-12-01T00:00:00Z").split;
    assert_cost(day.cost, cost(1.0, 0.4, 0.1, 0.75, 0.03));
    assert_splits_add_up_to_the_report(&report);
}

#[test]
fn an_agent_priced_model_splits_only_into_the_agent_price_in_its_hour() {
    let sessions = hourly_sessions();
    let report = hour_report(&sessions, holding("2026-12-01T00:00:00Z", true));
    let agent = report
        .models
        .iter()
        .find(|share| share.provider == Provider::OpenCode)
        .expect("the agent-priced model")
        .split;
    assert_cost(agent.cost, cost(0.0, 0.0, 0.0, 0.0, 0.0123));
    assert_eq!(agent.tokens, tokens(1_000, 500, 0, 0));
    let hour = bucket(&report, "2026-12-02T11:00:00Z").split;
    assert_cost(hour.cost, cost(1.0, 0.0, 0.0, 0.0, 0.0123));
    assert_eq!(hour.tokens, tokens(1_001_000, 500, 0, 0));
    assert_splits_add_up_to_the_report(&report);
}

#[test]
fn each_agent_of_a_day_carries_its_own_split() {
    let prices = two_model_prices();
    let mut ledger = empty_ledger(&prices);
    store_empty_days(&mut ledger, naive(2026, 11, 26), naive(2026, 11, 30));
    stored_day(
        &mut ledger,
        naive(2026, 12, 1),
        vec![
            table_row(OPUS, usage(2_000_000, 1_000_000, 0, 0, 0)),
            ledger_row(
                Provider::OpenCode,
                "glm-x",
                usage(3_000, 900, 0, 0, 0),
                TokenUsage::default(),
                0.03,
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
    let point = point_at(&report, "2026-12-01T00:00:00Z");
    let providers = point.providers.as_ref().expect("a known day");
    let claude = providers
        .iter()
        .find(|usage| usage.provider == Provider::Claude)
        .expect("Claude on that day");
    assert_cost(claude.split.cost, cost(2.0, 2.0, 0.0, 0.0, 0.0));
    assert_eq!(claude.split.tokens, tokens(2_000_000, 1_000_000, 0, 0));
    assert!(close(split_cost_total(&claude.split), claude.usd));
    let opencode = providers
        .iter()
        .find(|usage| usage.provider == Provider::OpenCode)
        .expect("OpenCode on that day");
    assert_cost(opencode.split.cost, cost(0.0, 0.0, 0.0, 0.0, 0.03));
    assert_eq!(opencode.split.tokens, tokens(3_000, 900, 0, 0));
    assert!(close(split_cost_total(&opencode.split), opencode.usd));
    let day = summed(providers.iter().map(|usage| &usage.split));
    assert_eq!(day, bucket(&report, "2026-12-01T00:00:00Z").split);
}

#[test]
fn a_model_group_row_carries_the_sum_of_its_members_splits() {
    let mut prices = two_model_prices();
    prices.set_price_settings(PriceSettings {
        prices: BTreeMap::from([(
            "claude".to_string(),
            ModelPrice {
                input: 2.0,
                output: 3.0,
                ..ModelPrice::default()
            }
            .into(),
        )]),
        groups: BTreeMap::from([(
            "claude".to_string(),
            vec![OPUS.to_string(), SONNET.to_string()],
        )]),
    });
    let report = stored_report(
        &prices,
        vec![
            table_row(OPUS, usage(1_000_000, 0, 0, 0, 0)),
            table_row(SONNET, usage(0, 1_000_000, 0, 0, 0)),
        ],
    );
    assert_eq!(report.models.len(), 1);
    let group = model(&report, &prices, OPUS);
    assert_eq!(group.label, "claude");
    assert_cost(group.split.cost, cost(2.0, 3.0, 0.0, 0.0, 0.0));
    assert_eq!(group.split.tokens, tokens(1_000_000, 1_000_000, 0, 0));
    assert!(close(split_cost_total(&group.split), group.usd));
}
