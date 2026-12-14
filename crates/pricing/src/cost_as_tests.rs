use super::tests::usage;
use super::*;

fn linked(id: &str, target: &str) -> (String, PriceOverride) {
    (
        id.to_string(),
        PriceOverride::Linked {
            model: target.to_string(),
        },
    )
}

fn custom(id: &str, input: f64) -> (String, PriceOverride) {
    (
        id.to_string(),
        ModelPrice {
            input,
            ..ModelPrice::default()
        }
        .into(),
    )
}

fn tiered(id: &str, input: f64, above: u64, tier_input: f64) -> (String, PriceOverride) {
    (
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
    )
}

type Case = (
    &'static str,
    Vec<(String, PriceOverride)>,
    &'static str,
    Speed,
    bool,
    Option<f64>,
);

#[test]
fn cost_as_resolves_like_the_prices_page() {
    let million = usage(1_000_000, 0, 0, 0, 0);
    let cases: Vec<Case> = vec![
        (
            "exact builtin",
            vec![],
            "claude-opus-5-5",
            Speed::Standard,
            false,
            Some(4.0),
        ),
        (
            "family match",
            vec![],
            "claude-opus-5-5-preview",
            Speed::Standard,
            false,
            Some(4.0),
        ),
        (
            "fast multiplier",
            vec![],
            "claude-opus-5-5",
            Speed::Fast,
            false,
            Some(8.0),
        ),
        (
            "unknown",
            vec![],
            "no-such-model",
            Speed::Standard,
            false,
            None,
        ),
        (
            "free",
            vec![],
            "<synthetic>",
            Speed::Standard,
            false,
            Some(0.0),
        ),
        (
            "custom override",
            vec![custom("my", 2.0)],
            "my",
            Speed::Standard,
            false,
            Some(2.0),
        ),
        (
            "custom ignores speed",
            vec![custom("my", 2.0)],
            "my",
            Speed::Fast,
            false,
            Some(2.0),
        ),
        (
            "link follows target",
            vec![linked("a", "claude-opus-5-5")],
            "a",
            Speed::Standard,
            false,
            Some(4.0),
        ),
        (
            "link chain",
            vec![custom("x", 3.0), linked("a", "x"), linked("b", "a")],
            "b",
            Speed::Standard,
            false,
            Some(3.0),
        ),
        (
            "link cycle is unpriced",
            vec![linked("a", "b"), linked("b", "a")],
            "a",
            Speed::Standard,
            false,
            None,
        ),
        (
            "row long-context flag takes the tier",
            vec![tiered("t", 1.0, 100_000, 5.0)],
            "t",
            Speed::Standard,
            true,
            Some(5.0),
        ),
        (
            "row flag clear takes the base",
            vec![tiered("t", 1.0, 100_000, 5.0)],
            "t",
            Speed::Standard,
            false,
            Some(1.0),
        ),
    ];
    for (name, overrides, model, speed, long, expected) in cases {
        let mut table = PriceTable::embedded();
        table.set_price_settings(overrides.into_iter().collect::<BTreeMap<_, _>>().into());
        assert_eq!(
            table.cost_as(model, &million, speed, long),
            expected,
            "{name}"
        );
    }
}

type HasPriceCase = (
    &'static str,
    Vec<(String, PriceOverride)>,
    &'static str,
    bool,
);

#[test]
fn has_price_asks_whether_a_model_resolves() {
    let cases: Vec<HasPriceCase> = vec![
        ("builtin", vec![], "claude-opus-5-5", true),
        ("family match", vec![], "claude-opus-5-5-preview", true),
        ("unknown", vec![], "no-such-model", false),
        ("free", vec![], "<synthetic>", true),
        ("custom override", vec![custom("my", 2.0)], "my", true),
        (
            "link cycle is unpriced",
            vec![linked("a", "b"), linked("b", "a")],
            "a",
            false,
        ),
    ];
    for (name, overrides, model, expected) in cases {
        let mut table = PriceTable::embedded();
        table.set_price_settings(overrides.into_iter().collect::<BTreeMap<_, _>>().into());
        assert_eq!(table.has_price(model), expected, "{name}");
    }
}
