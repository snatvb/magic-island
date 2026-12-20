use super::tests::usage;
use super::*;

fn above_threshold() -> TokenUsage {
    usage(150_000, 30_000, 5_000, 2_000, 1_000)
}

fn below_threshold() -> TokenUsage {
    usage(50_000, 10_000, 1_000, 500, 250)
}

fn at_threshold() -> TokenUsage {
    usage(100_000, 0, 0, 0, 0)
}

fn linked(target: &str) -> PriceOverride {
    PriceOverride::Linked {
        model: target.to_string(),
    }
}

fn custom_tiered() -> PriceOverride {
    PriceOverride::from(ModelPrice {
        input: 3.0,
        output: 15.0,
        long_context: Some(Box::new(Tier {
            above_prompt_tokens: 100_000,
            price: ModelPrice {
                input: 6.0,
                output: 22.5,
                ..ModelPrice::default()
            },
        })),
        ..ModelPrice::default()
    })
}

fn routed_custom() -> PriceOverride {
    PriceOverride::from(ModelPrice {
        input: 7.0,
        output: 1.0,
        ..ModelPrice::default()
    })
}

fn table_with(prices: Vec<(&str, PriceOverride)>, groups: Vec<(&str, Vec<&str>)>) -> PriceTable {
    let mut table = PriceTable::embedded();
    table.set_price_settings(PriceSettings {
        prices: prices
            .into_iter()
            .map(|(id, price)| (id.to_string(), price))
            .collect(),
        groups: groups
            .into_iter()
            .map(|(name, members)| {
                (
                    name.to_string(),
                    members.into_iter().map(str::to_string).collect(),
                )
            })
            .collect(),
    });
    table
}

struct Case {
    name: &'static str,
    table: PriceTable,
    model: &'static str,
    usage: TokenUsage,
    cost: Option<f64>,
    long_context: bool,
    priced_by_user: bool,
}

fn case(
    name: &'static str,
    table: PriceTable,
    model: &'static str,
    usage: TokenUsage,
    expected: (Option<f64>, bool, bool),
) -> Case {
    let (cost, long_context, priced_by_user) = expected;
    Case {
        name,
        table,
        model,
        usage,
        cost,
        long_context,
        priced_by_user,
    }
}

fn cases() -> Vec<Case> {
    vec![
        case(
            "embedded exact below tier",
            PriceTable::embedded(),
            "claude-haiku-5-5",
            below_threshold(),
            (Some(0.0101225), false, false),
        ),
        case(
            "embedded exact above tier",
            PriceTable::embedded(),
            "claude-haiku-5-5",
            above_threshold(),
            (Some(0.1525), true, false),
        ),
        case(
            "embedded exact at threshold",
            PriceTable::embedded(),
            "claude-haiku-5-5",
            at_threshold(),
            (Some(0.01), false, false),
        ),
        case(
            "embedded exact without tier",
            PriceTable::embedded(),
            "claude-opus-5-5",
            above_threshold(),
            (Some(1.219), false, false),
        ),
        case(
            "family mixed case above tier",
            PriceTable::embedded(),
            "Anthropic/Claude-HAIKU-20260101",
            above_threshold(),
            (Some(0.1525), true, false),
        ),
        case(
            "family mixed case without tier",
            PriceTable::embedded(),
            "Vendor/Claude-SONNET-9.1-Preview",
            below_threshold(),
            (Some(0.20235), false, false),
        ),
        case(
            "unknown model",
            PriceTable::embedded(),
            "no-such-model-xyz",
            above_threshold(),
            (None, false, false),
        ),
        case(
            "free model",
            PriceTable::embedded(),
            "<synthetic>",
            above_threshold(),
            (Some(0.0), false, false),
        ),
        case(
            "custom price above tier",
            table_with(vec![("my-custom", custom_tiered())], vec![]),
            "my-custom",
            above_threshold(),
            (Some(1.623), true, true),
        ),
        case(
            "custom price below tier",
            table_with(vec![("my-custom", custom_tiered())], vec![]),
            "my-custom",
            below_threshold(),
            (Some(0.30525), false, true),
        ),
        case(
            "link to a builtin model",
            table_with(vec![("my-link", linked("claude-haiku-5-5"))], vec![]),
            "my-link",
            above_threshold(),
            (Some(0.1525), true, true),
        ),
        case(
            "link chain to a builtin model",
            table_with(
                vec![("a", linked("b")), ("b", linked("claude-opus-5-5"))],
                vec![],
            ),
            "a",
            above_threshold(),
            (Some(1.219), false, true),
        ),
        case(
            "link cycle",
            table_with(vec![("a", linked("b")), ("b", linked("a"))], vec![]),
            "a",
            above_threshold(),
            (None, false, true),
        ),
        case(
            "link chain exactly at the override count",
            table_with(
                vec![("c1", linked("c2")), ("c2", linked("claude-haiku-5-5"))],
                vec![],
            ),
            "c1",
            above_threshold(),
            (Some(0.1525), true, true),
        ),
        case(
            "provider-routed override for a bare model",
            table_with(vec![("acme/private", routed_custom())], vec![]),
            "private",
            below_threshold(),
            (Some(0.37225), false, true),
        ),
        case(
            "group member without a group link",
            table_with(vec![], vec![("fleet", vec!["m1", "m2"])]),
            "m1",
            above_threshold(),
            (None, false, true),
        ),
        case(
            "group member linked to a model",
            table_with(
                vec![("fleet", linked("claude-opus-5-5"))],
                vec![("fleet", vec!["m1"])],
            ),
            "m1",
            above_threshold(),
            (Some(1.219), false, true),
        ),
        case(
            "link cycle through a group",
            table_with(vec![("g", linked("x"))], vec![("g", vec!["x"])]),
            "x",
            above_threshold(),
            (None, false, true),
        ),
    ]
}

#[test]
fn price_results_stay_locked_across_the_grid() {
    for case in cases() {
        check(&case);
    }
}

#[test]
fn model_pricing_stays_locked_across_the_grid() {
    for case in cases() {
        check_model_pricing(&case);
    }
}

fn check_model_pricing(case: &Case) {
    let table = &case.table;
    let model = case.model;
    let usage = &case.usage;
    let pricing = table.model_pricing(model);
    assert_cost(
        case.name,
        "ModelPricing cost_usd",
        pricing.cost_usd(usage, Speed::Standard),
        case.cost,
    );
    let reported_expected = if case.priced_by_user {
        case.cost
    } else {
        Some(0.5)
    };
    assert_cost(
        case.name,
        "ModelPricing cost_with_report reported",
        pricing.cost_with_report(usage, Speed::Standard, Some(0.5)),
        reported_expected,
    );
    assert_eq!(
        pricing.long_context(usage),
        case.long_context,
        "{} ModelPricing long_context",
        case.name
    );
    let row = pricing.cost_of_row(
        usage,
        &TokenUsage::default(),
        Speed::Standard,
        case.long_context,
        0.25,
    );
    let row_expected = if case.priced_by_user {
        case.cost.unwrap_or_default()
    } else {
        0.25
    };
    assert!(
        (row - row_expected).abs() < 1e-9,
        "{} ModelPricing cost_of_row: {row} != {row_expected}",
        case.name
    );
}

fn check(case: &Case) {
    let table = &case.table;
    let model = case.model;
    let usage = &case.usage;
    assert_cost(
        case.name,
        "cost_usd",
        table.cost_usd(model, usage, Speed::Standard),
        case.cost,
    );
    assert_cost(
        case.name,
        "cost_with_report",
        table.cost_with_report(model, usage, Speed::Standard, None),
        case.cost,
    );
    let reported_expected = if case.priced_by_user {
        case.cost
    } else {
        Some(0.5)
    };
    assert_cost(
        case.name,
        "cost_with_report reported",
        table.cost_with_report(model, usage, Speed::Standard, Some(0.5)),
        reported_expected,
    );
    assert_eq!(
        table.long_context(model, usage),
        case.long_context,
        "{} long_context",
        case.name
    );
    assert_eq!(
        table.priced_by_user(model),
        case.priced_by_user,
        "{} priced_by_user",
        case.name
    );
    let row = table.cost_of_row(
        model,
        usage,
        &TokenUsage::default(),
        Speed::Standard,
        case.long_context,
        0.25,
    );
    let row_expected = if case.priced_by_user {
        case.cost.unwrap_or_default()
    } else {
        0.25
    };
    assert!(
        (row - row_expected).abs() < 1e-9,
        "{} cost_of_row: {row} != {row_expected}",
        case.name
    );
}

fn assert_cost(name: &str, call: &str, actual: Option<f64>, expected: Option<f64>) {
    match (actual, expected) {
        (None, None) => {}
        (Some(actual), Some(expected)) => {
            assert!(
                (actual - expected).abs() < 1e-9,
                "{name} {call}: {actual} != {expected}"
            );
        }
        _ => panic!("{name} {call}: {actual:?} != {expected:?}"),
    }
}
