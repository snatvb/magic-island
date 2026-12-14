use super::override_tests::{flat, tiered};
use super::tests::{priced, usage};
use super::*;

fn linked(id: &str, target: &str) -> BTreeMap<String, PriceOverride> {
    BTreeMap::from([(
        id.to_string(),
        PriceOverride::Linked {
            model: target.to_string(),
        },
    )])
}

#[test]
fn builtin_models_lists_the_exact_table_ids_sorted() {
    let table = PriceTable::embedded();
    assert_eq!(
        table.builtin_models(),
        [
            "claude-fable-5-2",
            "claude-haiku-5-5",
            "claude-opus-5",
            "claude-opus-5-5",
            "claude-sonnet-5",
            "claude-sonnet-5-5",
            "gpt-5.3-codex",
            "gpt-6.1-sol",
            "gpt-6.2-sol",
        ]
    );
}

#[test]
fn offered_models_lists_builtin_and_seen_ids_that_resolve_to_a_price() {
    let mut table = PriceTable::from_json(
        r#"{"models":{"paid":{"input":1.0,"output":2.0,"cache_read":0.0,"cache_write_5m":0.0,"cache_write_1h":0.0}},"families":{"paid":"paid"},"free":["<synthetic>"]}"#,
    )
    .expect("valid price table");
    let mut overrides = flat("custom", 3.0);
    overrides.extend(linked("follows", "paid"));
    overrides.extend(linked("broken", "missing"));
    overrides.extend(linked("loop", "loop"));
    table.set_price_settings(overrides.into());
    let seen = [
        "custom",
        "follows",
        "broken",
        "loop",
        "paid-20261101",
        "<synthetic>",
    ];
    assert_eq!(
        table
            .offered_models(seen)
            .into_iter()
            .collect::<Vec<String>>(),
        ["custom", "follows", "paid", "paid-20261101"]
    );
    assert_eq!(
        table
            .offered_models(Vec::<String>::new())
            .into_iter()
            .collect::<Vec<String>>(),
        ["custom", "follows", "paid"],
        "a saved price is offered even when its model was not seen"
    );
}

#[test]
fn a_linked_model_looks_up_as_an_override() {
    let mut table = PriceTable::embedded();
    table.set_price_settings(linked("a", "claude-opus-5-5").into());
    let (price, source) = priced(table.lookup("a", &usage(1_000_000, 0, 0, 0, 0)));
    assert_eq!(source, PriceSource::Override);
    assert_eq!(price.input, 4.0);
}

#[test]
fn a_linked_model_follows_a_custom_priced_model() {
    let mut table = PriceTable::embedded();
    let mut overrides = flat("x", 2.0);
    overrides.insert(
        "a".to_string(),
        PriceOverride::Linked {
            model: "x".to_string(),
        },
    );
    table.set_price_settings(overrides.into());
    let (price, source) = priced(table.lookup("a", &usage(1_000_000, 0, 0, 0, 0)));
    assert_eq!(source, PriceSource::Override);
    assert_eq!(price.input, 2.0);
    assert_eq!(
        table.cost_usd("a", &usage(1_000_000, 0, 0, 0, 0), Speed::Standard),
        Some(2.0)
    );
}

#[test]
fn a_chain_of_links_resolves_to_the_end_models_price() {
    let mut table = PriceTable::embedded();
    table.set_price_settings(
        BTreeMap::from([
            (
                "a".to_string(),
                PriceOverride::Linked {
                    model: "b".to_string(),
                },
            ),
            (
                "b".to_string(),
                PriceOverride::Linked {
                    model: "claude-opus-5-5".to_string(),
                },
            ),
        ])
        .into(),
    );
    assert_eq!(
        table.cost_usd("a", &usage(1_000_000, 0, 0, 0, 0), Speed::Standard),
        Some(4.0)
    );
    let (_, source) = priced(table.lookup("a", &TokenUsage::default()));
    assert_eq!(source, PriceSource::Override);
}

#[test]
fn a_cycle_makes_every_model_on_it_unpriced() {
    let mut table = PriceTable::embedded();
    table.set_price_settings(
        BTreeMap::from([
            (
                "a".to_string(),
                PriceOverride::Linked {
                    model: "b".to_string(),
                },
            ),
            (
                "b".to_string(),
                PriceOverride::Linked {
                    model: "a".to_string(),
                },
            ),
        ])
        .into(),
    );
    assert_eq!(
        table.lookup("a", &TokenUsage::default()),
        PriceLookup::Unknown
    );
    assert_eq!(
        table.cost_usd("a", &usage(1_000_000, 0, 0, 0, 0), Speed::Standard),
        None
    );
    assert_eq!(
        table.lookup("b", &TokenUsage::default()),
        PriceLookup::Unknown
    );
}

#[test]
fn a_self_link_is_unpriced() {
    let mut table = PriceTable::embedded();
    table.set_price_settings(linked("a", "a").into());
    assert_eq!(
        table.lookup("a", &TokenUsage::default()),
        PriceLookup::Unknown
    );
    assert_eq!(
        table.cost_usd("a", &TokenUsage::default(), Speed::Standard),
        None
    );
}

#[test]
fn a_link_to_a_model_with_no_price_anywhere_is_unpriced() {
    let mut table = PriceTable::embedded();
    table.set_price_settings(linked("a", "gone-model").into());
    assert_eq!(
        table.lookup("a", &TokenUsage::default()),
        PriceLookup::Unknown
    );
    assert_eq!(
        table.cost_usd("a", &usage(1_000_000, 0, 0, 0, 0), Speed::Standard),
        None
    );
}

#[test]
fn a_linked_model_follows_a_free_model() {
    let mut table = PriceTable::embedded();
    table.set_price_settings(linked("a", "<synthetic>").into());
    assert_eq!(table.lookup("a", &TokenUsage::default()), PriceLookup::Free);
    assert_eq!(
        table.cost_usd("a", &usage(1_000_000, 0, 0, 0, 0), Speed::Standard),
        Some(0.0)
    );
}

#[test]
fn a_link_beats_an_agent_reported_cost() {
    let mut table = PriceTable::embedded();
    table.set_price_settings(linked("a", "claude-opus-5-5").into());
    assert_eq!(
        table.cost_with_report(
            "a",
            &usage(1_000_000, 0, 0, 0, 0),
            Speed::Standard,
            Some(0.5)
        ),
        Some(4.0)
    );
}

#[test]
fn a_linked_model_gets_its_targets_fast_multiplier() {
    let mut table = PriceTable::embedded();
    table.set_price_settings(linked("a", "claude-opus-5-5").into());
    assert_eq!(
        table.cost_usd("a", &usage(1_000_000, 0, 0, 0, 0), Speed::Standard),
        Some(4.0)
    );
    assert_eq!(
        table.cost_usd("a", &usage(1_000_000, 0, 0, 0, 0), Speed::Fast),
        Some(8.0)
    );
    assert_eq!(
        table.cost_of_row(
            "a",
            &usage(1_000_000, 0, 0, 0, 0),
            &TokenUsage::default(),
            Speed::Fast,
            false,
            0.0
        ),
        8.0
    );
}

#[test]
fn a_linked_model_follows_a_custom_price_with_no_multiplier() {
    let mut table = PriceTable::embedded();
    let mut overrides = flat("x", 3.0);
    overrides.insert(
        "a".to_string(),
        PriceOverride::Linked {
            model: "x".to_string(),
        },
    );
    table.set_price_settings(overrides.into());
    assert_eq!(
        table.cost_usd("a", &usage(1_000_000, 0, 0, 0, 0), Speed::Fast),
        Some(3.0)
    );
}

#[test]
fn a_linked_model_shares_its_targets_tier() {
    let mut table = PriceTable::embedded();
    table.set_price_settings(linked("a", "claude-haiku-5-5").into());
    assert_eq!(table.tiers().get("a"), Some(&100_000));
    assert!(table.long_context("a", &usage(150_000, 0, 0, 0, 0)));
    assert!(!table.long_context("a", &usage(100_000, 0, 0, 0, 0)));
}

#[test]
fn builtin_views_ignore_links() {
    let mut table = PriceTable::embedded();
    table.set_price_settings(linked("a", "claude-opus-5-5").into());
    assert_eq!(table.builtin_lookup("a"), PriceLookup::Unknown);
    assert_eq!(table.builtin_tier("a"), None);
}

#[test]
fn a_routed_link_prices_the_bare_model() {
    let mut table = PriceTable::embedded();
    table.set_price_settings(
        BTreeMap::from([(
            "gateway/a".to_string(),
            PriceOverride::Linked {
                model: "claude-opus-5-5".to_string(),
            },
        )])
        .into(),
    );
    assert_eq!(
        table.cost_usd("a", &usage(1_000_000, 0, 0, 0, 0), Speed::Standard),
        Some(4.0)
    );
}

#[test]
fn a_linked_model_prices_its_row_and_report_at_the_custom_price() {
    let mut table = PriceTable::embedded();
    let mut overrides = flat("x", 2.0);
    overrides.insert(
        "a".to_string(),
        PriceOverride::Linked {
            model: "x".to_string(),
        },
    );
    table.set_price_settings(overrides.into());
    assert_eq!(
        table.cost_of_row(
            "a",
            &usage(1_000_000, 0, 0, 0, 0),
            &TokenUsage::default(),
            Speed::Standard,
            false,
            0.7
        ),
        2.0
    );
    assert_eq!(
        table.cost_with_report(
            "a",
            &usage(1_000_000, 0, 0, 0, 0),
            Speed::Standard,
            Some(0.7)
        ),
        Some(2.0)
    );
}

#[test]
fn a_linked_model_to_a_free_model_prices_its_row_and_report_at_zero() {
    let mut table = PriceTable::embedded();
    table.set_price_settings(linked("a", "<synthetic>").into());
    assert_eq!(
        table.cost_of_row(
            "a",
            &usage(1_000_000, 0, 0, 0, 0),
            &TokenUsage::default(),
            Speed::Standard,
            false,
            0.7
        ),
        0.0
    );
    assert_eq!(
        table.cost_with_report(
            "a",
            &usage(1_000_000, 0, 0, 0, 0),
            Speed::Standard,
            Some(0.7)
        ),
        Some(0.0)
    );
}

#[test]
fn as_custom_exposes_the_custom_price_and_none_for_a_link() {
    let price = ModelPrice {
        input: 1.0,
        ..ModelPrice::default()
    };
    let custom = PriceOverride::Custom {
        price: price.clone(),
        based_on: None,
    };
    assert_eq!(custom.as_custom(), Some(&price));
    let linked = PriceOverride::Linked {
        model: "x".to_string(),
    };
    assert_eq!(linked.as_custom(), None);
}

#[test]
fn base_price_returns_the_resolved_price() {
    let mut table = PriceTable::embedded();
    assert_eq!(
        table.base_price("claude-opus-5-5").map(|p| p.input),
        Some(4.0)
    );
    let mut overrides = flat("x", 2.0);
    overrides.insert(
        "a".to_string(),
        PriceOverride::Linked {
            model: "x".to_string(),
        },
    );
    table.set_price_settings(overrides.into());
    assert_eq!(table.base_price("a").map(|p| p.input), Some(2.0));
    assert_eq!(table.base_price("<synthetic>"), None);
    assert_eq!(table.base_price("gone"), None);
}

#[test]
fn a_linked_model_shares_a_custom_target_tier() {
    let mut table = PriceTable::embedded();
    let mut overrides = tiered("x", 1.0, 50_000, 3.0);
    overrides.insert(
        "a".to_string(),
        PriceOverride::Linked {
            model: "x".to_string(),
        },
    );
    table.set_price_settings(overrides.into());
    assert_eq!(table.tiers().get("a"), Some(&50_000));
}

#[test]
fn a_built_in_model_with_a_broken_link_is_unpriced_on_every_path() {
    let mut cycle = linked("claude-haiku-5-5", "claude-opus-5-5");
    cycle.extend(linked("claude-opus-5-5", "claude-haiku-5-5"));
    let cases = [
        (linked("claude-haiku-5-5", "gone-model"), "claude-haiku-5-5"),
        (cycle, "claude-opus-5-5"),
    ];
    let tokens = usage(1_000_000, 0, 0, 0, 0);
    for (overrides, model) in cases {
        let mut table = PriceTable::embedded();
        table.set_price_settings(overrides.into());
        assert_eq!(table.cost_usd(model, &tokens, Speed::Fast), None, "{model}");
        for speed in [Speed::Standard, Speed::Fast] {
            let row = table.cost_of_row(model, &tokens, &tokens, speed, false, 0.0);
            assert_eq!(row, 0.0, "{model} {speed:?}");
        }
        assert_eq!(table.tiers().get(model), None, "{model}");
    }
}

#[test]
fn a_saved_entry_reads_as_a_link_a_copy_or_an_error() {
    let read = |json: &str| serde_json::from_str::<PriceOverride>(json).ok();
    let copy = |origin: Option<&str>| PriceOverride::Custom {
        price: ModelPrice {
            input: 1.0,
            ..ModelPrice::default()
        },
        based_on: origin.map(str::to_string),
    };
    let cases = [
        (
            r#"{"same_as":"x"}"#,
            Some(PriceOverride::Linked {
                model: "x".to_string(),
            }),
        ),
        (r#"{"same_as":""}"#, None),
        (r#"{"input":1.0,"based_on":"x"}"#, Some(copy(Some("x")))),
        (r#"{"input":1.0,"based_on":""}"#, None),
        (r#"{"input":1.0}"#, Some(copy(None))),
    ];
    for (json, expected) in cases {
        assert_eq!(read(json), expected, "{json}");
    }
}

#[test]
fn only_a_link_drops_the_built_in_tier_of_its_model() {
    let mut table = PriceTable::embedded();
    table.set_price_settings(flat("claude-haiku-5-5", 1.0).into());
    assert_eq!(table.tiers().get("claude-haiku-5-5"), Some(&100_000));
    table.set_price_settings(linked("claude-haiku-5-5", "claude-sonnet-5-5").into());
    assert_eq!(table.tiers().get("claude-haiku-5-5"), None);
}

#[test]
fn priced_by_user_holds_for_every_saved_entry_and_nothing_else() {
    let mut overrides = flat("own", 1.0);
    overrides.extend(linked("free-link", "<synthetic>"));
    overrides.extend(linked("broken-link", "gone-model"));
    let mut table = PriceTable::embedded();
    table.set_price_settings(overrides.into());
    for (model, expected) in [
        ("own", true),
        ("free-link", true),
        ("broken-link", true),
        ("claude-opus-5-5", false),
        ("no-such-model", false),
    ] {
        assert_eq!(table.priced_by_user(model), expected, "{model}");
    }
}
