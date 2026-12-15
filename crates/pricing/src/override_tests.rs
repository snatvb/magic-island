use super::tests::{priced, usage, within};
use super::*;

pub(super) fn flat(id: &str, input: f64) -> BTreeMap<String, PriceOverride> {
    BTreeMap::from([(
        id.to_string(),
        ModelPrice {
            input,
            ..ModelPrice::default()
        }
        .into(),
    )])
}

pub(super) fn tiered(
    id: &str,
    input: f64,
    above: u64,
    tier_input: f64,
) -> BTreeMap<String, PriceOverride> {
    BTreeMap::from([(
        id.to_string(),
        ModelPrice {
            input,
            long_context: Some(Box::new(Tier {
                above_prompt_tokens: above,
                price: ModelPrice {
                    input: tier_input,
                    ..ModelPrice::default()
                },
            })),
            ..ModelPrice::default()
        }
        .into(),
    )])
}

#[test]
fn override_priced_unlisted_model() {
    let mut table = PriceTable::embedded();
    table.set_price_settings(flat("qwen3.8-flash-next", 1.0).into());
    let (price, source) = priced(table.lookup("qwen3.8-flash-next", &usage(1_000_000, 0, 0, 0, 0)));
    assert_eq!(source, PriceSource::Override);
    assert_eq!(price.input, 1.0);
    assert_eq!(
        table.cost_usd(
            "qwen3.8-flash-next",
            &usage(1_000_000, 0, 0, 0, 0),
            Speed::Standard
        ),
        Some(1.0)
    );
}

fn routed(keys: &[(&str, f64)]) -> PriceTable {
    let mut table = PriceTable::embedded();
    table.set_price_settings(
        keys.iter()
            .flat_map(|(key, input)| flat(key, *input))
            .collect::<BTreeMap<_, _>>()
            .into(),
    );
    table
}

fn million_input_cost(table: &PriceTable, model: &str) -> Option<f64> {
    table.cost_usd(model, &usage(1_000_000, 0, 0, 0, 0), Speed::Standard)
}

#[test]
fn an_override_routed_through_a_provider_prices_the_bare_model_id() {
    let table = routed(&[("gateway/qwen3.8-flash-next", 0.5)]);
    let (price, source) = priced(table.lookup("qwen3.8-flash-next", &TokenUsage::default()));
    assert_eq!(source, PriceSource::Override);
    assert_eq!(price.input, 0.5);
    assert_eq!(million_input_cost(&table, "qwen3.8-flash-next"), Some(0.5));
    assert_eq!(
        table.cost_with_report(
            "qwen3.8-flash-next",
            &usage(1_000_000, 0, 0, 0, 0),
            Speed::Standard,
            Some(9.0)
        ),
        Some(0.5)
    );
    assert_eq!(
        table.cost_of_row(
            "qwen3.8-flash-next",
            &usage(1_000_000, 0, 0, 0, 0),
            &TokenUsage::default(),
            Speed::Standard,
            false,
            0.0
        ),
        0.5
    );
    assert_eq!(million_input_cost(&table, "flash-next"), None);
}

#[test]
fn a_routed_override_never_reprices_a_model_the_builtin_table_knows() {
    let table = routed(&[
        ("gateway/claude-opus-5-5", 0.1),
        ("gateway/claude-haiku-5-5", 0.1),
    ]);
    assert_eq!(million_input_cost(&table, "claude-opus-5-5"), Some(4.0));
    assert_eq!(
        table.cost_usd(
            "claude-opus-5-5",
            &usage(1_000_000, 0, 0, 0, 0),
            Speed::Fast
        ),
        Some(8.0)
    );
    let (_price, source) = priced(table.lookup("claude-opus-5-5", &TokenUsage::default()));
    assert_eq!(source, PriceSource::Exact);
    assert!(within(
        table.cost_usd(
            "claude-haiku-5-5",
            &usage(150_000, 0, 0, 0, 0),
            Speed::Standard
        ),
        0.075
    ));
    assert_eq!(
        million_input_cost(&table, "gateway/claude-opus-5-5"),
        Some(0.1)
    );
}

#[test]
fn two_providers_routing_the_same_model_leave_it_unpriced() {
    let table = routed(&[
        ("gateway/qwen3.8-flash-next", 0.5),
        ("other/qwen3.8-flash-next", 0.7),
    ]);
    assert_eq!(
        table.lookup("qwen3.8-flash-next", &TokenUsage::default()),
        PriceLookup::Unknown
    );
    assert_eq!(million_input_cost(&table, "qwen3.8-flash-next"), None);
}

#[test]
fn an_exact_override_wins_over_a_routed_one() {
    let table = routed(&[
        ("qwen3.8-flash-next", 2.0),
        ("gateway/qwen3.8-flash-next", 0.5),
        ("other/qwen3.8-flash-next", 0.7),
    ]);
    assert_eq!(million_input_cost(&table, "qwen3.8-flash-next"), Some(2.0));
    assert_eq!(
        million_input_cost(&table, "gateway/qwen3.8-flash-next"),
        Some(0.5)
    );
}

#[test]
fn override_beats_table_and_fast_multiplier() {
    let mut table = PriceTable::embedded();
    table.set_price_settings(flat("claude-opus-5-5", 1.0).into());
    let cost = table.cost_usd(
        "claude-opus-5-5",
        &usage(1_000_000, 0, 0, 0, 0),
        Speed::Fast,
    );
    assert_eq!(cost, Some(1.0));
}

#[test]
fn empty_overrides_clear_previous_ones() {
    let mut table = PriceTable::embedded();
    table.set_price_settings(flat("claude-opus-5-5", 1.0).into());
    table.set_price_settings(BTreeMap::new().into());
    let (_, source) = priced(table.lookup("claude-opus-5-5", &TokenUsage::default()));
    assert_eq!(source, PriceSource::Exact);
}

#[test]
fn builtin_lookup_ignores_the_override_on_an_exact_model() {
    let mut table = PriceTable::embedded();
    table.set_price_settings(flat("claude-opus-5", 9.0).into());
    let (price, source) = priced(table.builtin_lookup("claude-opus-5"));
    assert_eq!(source, PriceSource::Exact);
    assert_eq!(price.input, 5.0);
    let (override_price, override_source) =
        priced(table.lookup("claude-opus-5", &TokenUsage::default()));
    assert_eq!(override_source, PriceSource::Override);
    assert_eq!(override_price.input, 9.0);
}

#[test]
fn cost_with_report_uses_the_reported_price_when_unpriced() {
    let table = PriceTable::embedded();
    let cost = table.cost_with_report(
        "qwen3.8-flash-next",
        &usage(1_000, 500, 0, 0, 0),
        Speed::Standard,
        Some(0.5),
    );
    assert_eq!(cost, Some(0.5));
}

#[test]
fn cost_with_report_ignores_zero_and_missing_reported() {
    let table = PriceTable::embedded();
    assert_eq!(
        table.cost_with_report(
            "claude-opus-5-5",
            &usage(1_000_000, 0, 0, 0, 0),
            Speed::Standard,
            None
        ),
        Some(4.0)
    );
    assert_eq!(
        table.cost_with_report(
            "claude-opus-5-5",
            &usage(1_000_000, 0, 0, 0, 0),
            Speed::Standard,
            Some(0.0)
        ),
        Some(4.0)
    );
    assert_eq!(
        table.cost_with_report(
            "qwen3.8-flash-next",
            &usage(0, 0, 0, 0, 0),
            Speed::Standard,
            Some(0.0)
        ),
        None
    );
}

#[test]
fn cost_with_report_lets_the_override_beat_the_report() {
    let mut table = PriceTable::embedded();
    table.set_price_settings(flat("qwen3.8-flash-next", 1.0).into());
    let cost = table.cost_with_report(
        "qwen3.8-flash-next",
        &usage(1_000_000, 0, 0, 0, 0),
        Speed::Standard,
        Some(0.5),
    );
    assert_eq!(cost, Some(1.0));
}

#[test]
fn a_user_price_tier_applies_above_its_own_threshold() {
    let mut table = PriceTable::embedded();
    table.set_price_settings(tiered("qwen3.8-flash-next", 1.0, 50_000, 3.0).into());
    assert!(
        within(
            table.cost_usd(
                "qwen3.8-flash-next",
                &usage(50_000, 0, 0, 0, 0),
                Speed::Standard
            ),
            0.05
        ),
        "the price at the threshold must stay the base one"
    );
    assert!(
        within(
            table.cost_usd(
                "qwen3.8-flash-next",
                &usage(50_001, 0, 0, 0, 0),
                Speed::Standard
            ),
            50_001.0 * 3.0 / 1_000_000.0
        ),
        "the price above the threshold must be the tier one"
    );
    assert!(table.long_context("qwen3.8-flash-next", &usage(60_000, 0, 0, 0, 0)));
    assert!(!table.long_context("qwen3.8-flash-next", &usage(40_000, 0, 0, 0, 0)));
}

#[test]
fn a_routed_override_tier_prices_the_bare_model_above_the_threshold() {
    let mut table = PriceTable::embedded();
    table.set_price_settings(tiered("gateway/qwen3.8-flash-next", 0.5, 200_000, 1.5).into());
    assert!(
        within(
            table.cost_usd(
                "qwen3.8-flash-next",
                &usage(100_000, 0, 0, 0, 0),
                Speed::Standard
            ),
            0.05
        ),
        "the routed base price must apply below the threshold"
    );
    let above = usage(200_001, 0, 0, 0, 0);
    assert!(
        within(
            table.cost_usd("qwen3.8-flash-next", &above, Speed::Standard),
            200_001.0 * 1.5 / 1_000_000.0
        ),
        "the routed tier must price the bare model above its threshold"
    );
    assert!(table.long_context("qwen3.8-flash-next", &above));
    assert_eq!(
        table.cost_with_report("qwen3.8-flash-next", &above, Speed::Standard, Some(9.0)),
        Some(200_001.0 * 1.5 / 1_000_000.0)
    );
}

#[test]
fn an_override_row_prices_with_its_stored_tier_flag() {
    let mut table = PriceTable::embedded();
    table.set_price_settings(tiered("qwen3.8-flash-next", 1.0, 100_000, 3.0).into());
    let tokens = usage(200_000, 0, 0, 0, 0);
    assert!(
        within(
            Some(table.cost_of_row(
                "qwen3.8-flash-next",
                &tokens,
                &TokenUsage::default(),
                Speed::Standard,
                true,
                0.0
            )),
            0.6
        ),
        "a row stored with the tier flag must use the tier price"
    );
    assert!(
        within(
            Some(table.cost_of_row(
                "qwen3.8-flash-next",
                &tokens,
                &TokenUsage::default(),
                Speed::Standard,
                false,
                0.0
            )),
            0.2
        ),
        "a row stored without the tier flag must use the base price"
    );
}

#[test]
fn tiers_lists_user_tiers_beside_the_built_in_ones() {
    let mut table = PriceTable::from_json(
        r#"{"models":{
            "flat-1":{"input":1.0,"output":2.0},
            "tiered-1":{"input":1.0,"output":2.0,
                "long_context":{"above_prompt_tokens":100000,"input":2.0,"output":4.0}}},
            "families":{}}"#,
    )
    .unwrap();
    table.set_price_settings(tiered("qwen3.8-flash-next", 1.0, 200_000, 3.0).into());
    assert_eq!(
        table.tiers(),
        BTreeMap::from([
            ("qwen3.8-flash-next".to_string(), 200_000),
            ("tiered-1".to_string(), 100_000),
        ])
    );
}

#[test]
fn builtin_tier_reports_the_built_in_threshold_and_none_otherwise() {
    let table = PriceTable::embedded();
    let tier = table
        .builtin_tier("claude-haiku-5-5")
        .expect("haiku has a tier");
    assert_eq!(tier.above_prompt_tokens, 100_000);
    assert_eq!(tier.price.input, 0.50);
    assert_eq!(tier.price.output, 2.50);
    assert_eq!(tier.price.cache_read, Some(0.05));
    assert_eq!(tier.price.cache_write_5m, Some(0.625));
    assert_eq!(tier.price.cache_write_1h, Some(1.0));
    assert_eq!(table.builtin_tier("claude-opus-5-5"), None);
    assert_eq!(table.builtin_tier("qwen3.8-flash-next"), None);
    let mut table = PriceTable::embedded();
    table.set_price_settings(tiered("claude-opus-5-5", 1.0, 200_000, 3.0).into());
    assert_eq!(
        table.builtin_tier("claude-opus-5-5"),
        None,
        "a user tier must not be reported as a built-in one"
    );
}
