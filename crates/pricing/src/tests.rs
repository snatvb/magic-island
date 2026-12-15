use super::*;

pub(super) fn usage(
    input: u64,
    output: u64,
    cache_read: u64,
    cache_write_5m: u64,
    cache_write_1h: u64,
) -> TokenUsage {
    TokenUsage {
        input,
        output,
        cache_read,
        cache_write_5m,
        cache_write_1h,
    }
}

pub(super) fn priced(lookup: PriceLookup) -> (ModelPrice, PriceSource) {
    match lookup {
        PriceLookup::Priced { price, source } => (price, source),
        other => panic!("expected a priced lookup, got {other:?}"),
    }
}

pub(super) fn within(cost: Option<f64>, expected: f64) -> bool {
    cost.is_some_and(|cost| (cost - expected).abs() < 1e-9)
}

#[test]
fn opus_input_one_million_standard() {
    let table = PriceTable::embedded();
    let cost = table.cost_usd(
        "claude-opus-5-5",
        &usage(1_000_000, 0, 0, 0, 0),
        Speed::Standard,
    );
    assert_eq!(cost, Some(4.0));
}

#[test]
fn an_unset_cache_rate_falls_back_to_the_input_rate() {
    let mut table =
        PriceTable::from_json(r#"{"models":{"m":{"input":3.0,"output":5.0}},"families":{}}"#)
            .unwrap();
    table.set_price_settings(
        BTreeMap::from([(
            "m".to_string(),
            ModelPrice {
                input: 3.0,
                output: 5.0,
                ..Default::default()
            }
            .into(),
        )])
        .into(),
    );
    assert!(
        within(
            table.cost_as("m", &usage(0, 0, 1_000_000, 0, 0), Speed::Standard, false),
            3.0
        ),
        "cache read"
    );
    assert!(
        within(
            table.cost_as("m", &usage(0, 0, 0, 1_000_000, 0), Speed::Standard, false),
            3.0
        ),
        "cache write 5m"
    );
    assert!(
        within(
            table.cost_as("m", &usage(0, 0, 0, 0, 1_000_000), Speed::Standard, false),
            3.0
        ),
        "cache write 1h"
    );
}

#[test]
fn an_explicit_zero_cache_rate_is_free() {
    let mut table =
        PriceTable::from_json(r#"{"models":{"m":{"input":3.0,"output":5.0}},"families":{}}"#)
            .unwrap();
    table.set_price_settings(
        BTreeMap::from([(
            "m".to_string(),
            ModelPrice {
                input: 3.0,
                output: 5.0,
                cache_read: Some(0.0),
                cache_write_5m: Some(0.0),
                cache_write_1h: Some(0.0),
                ..Default::default()
            }
            .into(),
        )])
        .into(),
    );
    assert_eq!(
        table.cost_as(
            "m",
            &usage(0, 0, 1_000_000, 1_000_000, 1_000_000),
            Speed::Standard,
            false
        ),
        Some(0.0)
    );
}

#[test]
fn opus_output_one_million_fast_doubles() {
    let table = PriceTable::embedded();
    let cost = table.cost_usd(
        "claude-opus-5-5",
        &usage(0, 1_000_000, 0, 0, 0),
        Speed::Fast,
    );
    assert_eq!(cost, Some(40.0));
}

#[test]
fn opus_all_fields_sum_to_base_rates() {
    let table = PriceTable::embedded();
    let cost = table.cost_usd(
        "claude-opus-5-5",
        &usage(1_000_000, 1_000_000, 1_000_000, 1_000_000, 1_000_000),
        Speed::Standard,
    );
    assert!(within(cost, 37.2), "{cost:?}");
}

#[test]
fn haiku_at_threshold_uses_base_price() {
    let table = PriceTable::embedded();
    let cost = table.cost_usd(
        "claude-haiku-5-5",
        &usage(100_000, 0, 0, 0, 0),
        Speed::Standard,
    );
    assert!(within(cost, 0.01), "{cost:?}");
}

#[test]
fn work_tokens_count_input_output_and_cache_writes_but_not_cache_reads() {
    assert_eq!(
        usage(1_000, 500, 9_000, 100, 50).work_tokens(),
        1_000 + 500 + 100 + 50
    );
    assert_eq!(usage(0, 0, 0, 0, 0).work_tokens(), 0);
    assert_eq!(usage(0, 0, 7_777, 0, 0).work_tokens(), 0);
}

#[test]
fn haiku_above_threshold_uses_tier_price() {
    let table = PriceTable::embedded();
    let cost = table.cost_usd(
        "claude-haiku-5-5",
        &usage(100_001, 0, 0, 0, 0),
        Speed::Standard,
    );
    assert!(within(cost, 100_001.0 * 0.50 / 1_000_000.0), "{cost:?}");
}

#[test]
fn haiku_tier_triggers_on_prompt_tokens_across_fields() {
    let table = PriceTable::embedded();
    let cost = table.cost_usd(
        "claude-haiku-5-5",
        &usage(60_000, 0, 60_000, 0, 0),
        Speed::Standard,
    );
    assert!(within(cost, 0.033), "{cost:?}");
}

#[test]
fn haiku_cache_writes_count_toward_the_tier() {
    let table = PriceTable::embedded();
    let cost = table.cost_usd(
        "claude-haiku-5-5",
        &usage(50_000, 0, 0, 30_000, 30_000),
        Speed::Standard,
    );
    assert!(
        within(
            cost,
            (50_000.0 * 0.50 + 30_000.0 * 0.625 + 30_000.0 * 1.0) / 1_000_000.0
        ),
        "{cost:?}"
    );
}

#[test]
fn family_of_agrees_with_lookup_and_short_model() {
    let table = PriceTable::embedded();
    assert_eq!(table.family_of("claude-opus-haiku-x"), Some("haiku"));
    assert_eq!(
        crate::model_name::short_model(&table, "claude-opus-haiku-x"),
        "haiku"
    );
    let (price, source) = priced(table.lookup("claude-opus-haiku-x", &usage(0, 0, 0, 0, 0)));
    assert_eq!(source, PriceSource::Family);
    assert_eq!(price.input, 0.10);
}

#[test]
fn unknown_suffix_resolves_to_family() {
    let table = PriceTable::embedded();
    let (price, source) = priced(table.lookup("claude-opus-5-5[1m]", &usage(0, 0, 0, 0, 0)));
    assert_eq!(source, PriceSource::Family);
    assert_eq!(price.input, 4.0);
}

#[test]
fn family_match_is_case_insensitive() {
    let table = PriceTable::embedded();
    let (price, source) = priced(table.lookup("CLAUDE-SONNET-9", &usage(0, 0, 0, 0, 0)));
    assert_eq!(source, PriceSource::Family);
    assert_eq!(price.input, 2.0);
    assert_eq!(price.output, 10.0);
}

#[test]
fn synthetic_is_free() {
    let table = PriceTable::embedded();
    assert_eq!(
        table.lookup("<synthetic>", &TokenUsage::default()),
        PriceLookup::Free
    );
    assert_eq!(
        table.cost_usd("<synthetic>", &TokenUsage::default(), Speed::Standard),
        Some(0.0)
    );
    assert_eq!(
        table.cost_of_tokens(
            "<synthetic>",
            &usage(1_000, 1_000, 0, 0, 0),
            Speed::Fast,
            true
        ),
        Some(0.0)
    );
}

#[test]
fn unlisted_model_is_unknown() {
    let table = PriceTable::embedded();
    assert_eq!(
        table.lookup("qwen3.8-flash-next", &TokenUsage::default()),
        PriceLookup::Unknown
    );
    assert_eq!(
        table.cost_usd(
            "qwen3.8-flash-next",
            &TokenUsage::default(),
            Speed::Standard
        ),
        None
    );
}

#[test]
fn malformed_json_is_rejected() {
    assert!(PriceTable::from_json("{").is_err());
}

#[test]
fn embedded_table_has_fable_exact() {
    let table = PriceTable::embedded();
    let (_, source) = priced(table.lookup("claude-fable-5-2", &TokenUsage::default()));
    assert_eq!(source, PriceSource::Exact);
}

#[test]
fn max_each_takes_field_wise_maximum() {
    let left = usage(1, 5, 0, 0, 0);
    let right = usage(3, 2, 0, 0, 0);
    assert_eq!(left.max_each(right), usage(3, 5, 0, 0, 0));
}

#[test]
fn price_input_parses_the_documented_forms() {
    for (text, expected) in [
        ("", 0.0),
        ("   ", 0.0),
        ("3", 3.0),
        (" 3 ", 3.0),
        ("$3", 3.0),
        ("1.25", 1.25),
        ("1,25", 1.25),
        ("0", 0.0),
        ("-0", 0.0),
    ] {
        assert_eq!(parse_price_input(text), Ok(expected), "{text:?}");
    }
}

#[test]
fn price_input_rejects_negative_values() {
    assert_eq!(parse_price_input("-1"), Err(PriceInputError::Negative));
    assert_eq!(parse_price_input("-0.5"), Err(PriceInputError::Negative));
}

#[test]
fn price_input_rejects_everything_that_is_not_a_finite_number() {
    for text in ["abc", "1,2,3", "1.2,3", "1e999", "inf", "NaN", "$"] {
        assert_eq!(
            parse_price_input(text),
            Err(PriceInputError::NotANumber),
            "{text:?}"
        );
    }
}

#[test]
fn price_input_accepts_the_bound_and_rejects_beyond_it() {
    assert_eq!(parse_price_input("10000"), Ok(10000.0));
    assert_eq!(parse_price_input("$10000"), Ok(10000.0));
    assert_eq!(
        parse_price_input("10000.01"),
        Err(PriceInputError::TooLarge)
    );
    assert_eq!(parse_price_input("1e300"), Err(PriceInputError::TooLarge));
}

#[test]
fn a_negative_zero_price_is_stored_as_positive_zero() {
    let parsed = parse_price_input("-0").expect("zero is a valid price");
    assert_eq!(parsed, 0.0);
    assert!(parsed.is_sign_positive());
}

#[test]
fn format_price_keeps_at_most_four_decimals_without_trailing_zeros() {
    assert_eq!(format_price(5.0), "5");
    assert_eq!(format_price(0.5), "0.5");
    assert_eq!(format_price(6.25), "6.25");
    assert_eq!(format_price(0.30000001), "0.3");
    assert_eq!(format_price(0.0), "0");
    assert_eq!(format_price(1.23456), "1.2346");
}

#[test]
fn builtin_lookup_reports_a_family_match() {
    let table = PriceTable::embedded();
    let (price, source) = priced(table.builtin_lookup("claude-opus-9-test"));
    assert_eq!(source, PriceSource::Family);
    assert_eq!(price.input, 4.0);
}

#[test]
fn builtin_lookup_reports_free_and_unknown() {
    let table = PriceTable::embedded();
    assert_eq!(table.builtin_lookup("<synthetic>"), PriceLookup::Free);
    assert_eq!(
        table.builtin_lookup("qwen3.8-flash-next"),
        PriceLookup::Unknown
    );
}

#[test]
fn threshold_input_parses_whole_tokens_with_a_default() {
    assert_eq!(parse_threshold(""), Ok(DEFAULT_TIER_THRESHOLD));
    assert_eq!(parse_threshold("   "), Ok(DEFAULT_TIER_THRESHOLD));
    assert_eq!(parse_threshold(" 300000 "), Ok(300_000));
    assert_eq!(parse_threshold("200,000"), Ok(200_000));
    assert_eq!(parse_threshold("0"), Ok(0));
    assert_eq!(parse_threshold("abc"), Err(PriceInputError::NotANumber));
    assert_eq!(parse_threshold("-5"), Err(PriceInputError::NotANumber));
    assert_eq!(parse_threshold("1e9"), Err(PriceInputError::NotANumber));
    assert_eq!(
        parse_threshold("9223372036854775807"),
        Ok(9_223_372_036_854_775_807)
    );
    assert_eq!(
        parse_threshold("9223372036854775808"),
        Err(PriceInputError::TooLarge)
    );
}

#[test]
fn cost_of_tokens_reads_the_built_in_table_and_groups() {
    let mut table = PriceTable::embedded();
    table.set_price_settings(super::override_tests::flat("claude-opus-5-5", 1.0).into());
    let tokens = usage(1_000_000, 0, 0, 0, 0);
    let cases = [
        ("claude-opus-5-5", Speed::Standard, Some(4.0)),
        ("claude-opus-5-5", Speed::Fast, Some(8.0)),
        ("claude-sonnet-9", Speed::Standard, Some(2.0)),
        ("no-such-model", Speed::Standard, None),
    ];
    for (model, speed, expected) in cases {
        assert_eq!(
            table.cost_of_tokens(model, &tokens, speed, false),
            expected,
            "{model} {speed:?}"
        );
    }
    let mut grouped = PriceTable::embedded();
    grouped.set_price_settings(PriceSettings {
        prices: BTreeMap::from([(
            "local".to_string(),
            ModelPrice {
                input: 7.0,
                ..ModelPrice::default()
            }
            .into(),
        )]),
        groups: BTreeMap::from([("local".to_string(), vec!["claude-opus-5-5".to_string()])]),
    });
    assert_eq!(
        grouped.cost_of_tokens("claude-opus-5-5", &tokens, Speed::Standard, false),
        Some(7.0),
        "a group member reads the group price"
    );
}

#[test]
fn provider_group_takes_the_slash_head_then_the_price_file_then_other() {
    let table = PriceTable::embedded();
    let cases = [
        ("opencode/claude-haiku-5-5", "opencode"),
        ("openrouter/meta/x", "openrouter"),
        ("basalt-pc/qwen4-35b-a3b", "basalt-pc"),
        ("claude-opus-5-5", "claude"),
        ("gpt-6.2-sol", "openai"),
        ("mystery-model", "other"),
    ];
    for (id, group) in cases {
        assert_eq!(provider_group(&table, id), group, "{id}");
    }
}
