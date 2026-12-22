use super::suggest_group_name;
use super::*;
use crate::tests::{priced, usage, within};
use crate::{ModelPrice, PriceLookup, PriceSource, Speed, Tier, TokenUsage};

fn table() -> PriceTable {
    PriceTable::from_json(
        r#"{"models":{"gpt-a":{"input":1.0,"output":2.0},"gpt-b":{"input":3.0,"output":4.0,"long_context":{"above_prompt_tokens":100000,"input":5.0}}},"families":{},"free":["free-model"]}"#,
    )
    .unwrap()
}

fn grouped(groups: &[(&str, &[&str])]) -> PriceSettings {
    PriceSettings {
        groups: groups
            .iter()
            .map(|(name, members)| {
                (
                    (*name).to_string(),
                    members.iter().map(|id| id.to_string()).collect(),
                )
            })
            .collect(),
        ..PriceSettings::default()
    }
}

fn local_group() -> PriceSettings {
    let mut settings = grouped(&[("local", &["gpt-a", "gpt-b"])]);
    settings.prices.insert(
        "local".to_string(),
        ModelPrice {
            input: 10.0,
            output: 20.0,
            ..ModelPrice::default()
        }
        .into(),
    );
    settings
}

#[test]
fn a_member_resolves_to_the_group_price_and_is_linked() {
    let mut table = table();
    table.set_price_settings(local_group());
    let (price, source) = priced(table.lookup("gpt-a", &TokenUsage::default()));
    assert_eq!(price.input, 10.0);
    assert_eq!(source, PriceSource::Override);
    assert!(table.priced_by_user("gpt-a"));
    assert_eq!(table.group_of("gpt-a"), Some("local"));
    assert_eq!(table.group_of("gpt-b"), Some("local"));
    assert_eq!(table.group_of("gpt-c"), None);
}

#[test]
fn a_member_edit_beats_the_group() {
    let mut table = table();
    let mut settings = local_group();
    settings.prices.insert(
        "gpt-a".to_string(),
        ModelPrice {
            input: 99.0,
            ..ModelPrice::default()
        }
        .into(),
    );
    table.set_price_settings(settings);
    let (price, source) = priced(table.lookup("gpt-a", &TokenUsage::default()));
    assert_eq!(price.input, 99.0);
    assert_eq!(source, PriceSource::Override);
}

#[test]
fn a_same_as_target_that_is_a_member_goes_through_the_group() {
    let mut table = table();
    let mut settings = local_group();
    settings.prices.insert(
        "copy".to_string(),
        PriceOverride::Linked {
            model: "gpt-a".to_string(),
        },
    );
    table.set_price_settings(settings);
    let (price, source) = priced(table.lookup("copy", &TokenUsage::default()));
    assert_eq!(price.input, 10.0);
    assert_eq!(source, PriceSource::Override);
}

#[test]
fn a_duplicate_id_belongs_to_the_group_that_comes_first_by_name() {
    let mut table = table();
    table.set_price_settings(grouped(&[("b-group", &["m1"]), ("a-group", &["m1"])]));
    assert_eq!(table.group_of("m1"), Some("a-group"));
}

#[test]
fn a_member_equal_to_a_group_name_is_dropped_and_breaks_the_chain() {
    let mut table = table();
    table.set_price_settings(grouped(&[("g", &["g", "m"]), ("m", &["z"])]));
    assert_eq!(table.group_of("g"), None);
    assert_eq!(table.group_of("m"), None);
    assert_eq!(table.group_of("z"), Some("m"));
}

#[test]
fn a_free_member_is_rejected_and_an_empty_group_dies() {
    let mut table = table();
    table.set_price_settings(grouped(&[("g", &["free-model", ""]), ("h", &[""])]));
    assert_eq!(table.group_of("free-model"), None);
    assert_eq!(table.group_of(""), None);
    assert_eq!(table.group_names().count(), 0);
}

#[test]
fn an_unmapped_model_resolves_as_before() {
    let mut table = table();
    table.set_price_settings(grouped(&[("local", &["gpt-a"])]));
    let (price, source) = priced(table.lookup("gpt-b", &TokenUsage::default()));
    assert_eq!(price.input, 3.0);
    assert_eq!(source, PriceSource::Exact);
}

#[test]
fn both_id_forms_join_the_group_by_exact_match() {
    let mut table = table();
    table.set_price_settings(grouped(&[("g", &["ollama/x", "x"])]));
    assert_eq!(table.group_of("ollama/x"), Some("g"));
    assert_eq!(table.group_of("x"), Some("g"));
    assert_eq!(table.group_of("ollama/x2"), None);
}

#[test]
fn a_group_named_like_a_model_prices_its_members_as_that_model() {
    let mut table = table();
    table.set_price_settings(grouped(&[("gpt-a", &["m"])]));
    let (price, _) = priced(table.lookup("m", &TokenUsage::default()));
    assert_eq!(price.input, 1.0);
}

#[test]
fn cost_of_tokens_and_builtin_lookup_see_the_group_price() {
    let mut table = table();
    table.set_price_settings(local_group());
    let tokens = usage(1_000_000, 0, 0, 0, 0);
    assert!(within(
        table.cost_of_tokens("gpt-a", &tokens, Speed::Standard, false),
        10.0
    ));
    let (price, source) = priced(table.builtin_lookup("gpt-a"));
    assert_eq!(price.input, 10.0);
    assert_eq!(source, PriceSource::Override);
}

#[test]
fn the_group_price_beats_the_agent_report() {
    let mut table = table();
    table.set_price_settings(local_group());
    let tokens = usage(1_000_000, 0, 0, 0, 0);
    assert!(within(
        table.cost_with_report("gpt-a", &tokens, Speed::Standard, Some(99.0)),
        10.0
    ));
    assert!(within(
        Some(table.cost_of_row("gpt-a", &tokens, &tokens, Speed::Standard, false, 99.0)),
        10.0
    ));
}

#[test]
fn the_fast_multiplier_comes_from_the_group_name_entry() {
    let mut table = PriceTable::from_json(
        r#"{"models":{"fg":{"input":1.0,"fast_multiplier":3.0}},"families":{}}"#,
    )
    .unwrap();
    table.set_price_settings(grouped(&[("fg", &["m"])]));
    let tokens = usage(1_000_000, 0, 0, 0, 0);
    assert!(within(
        table.cost_of_tokens("m", &tokens, Speed::Fast, false),
        3.0
    ));
}

#[test]
fn a_member_takes_the_group_threshold_and_its_own_override_wins() {
    let mut table = table();
    let mut settings = local_group();
    settings.prices.insert(
        "own".to_string(),
        PriceOverride::Custom {
            price: ModelPrice {
                input: 1.0,
                long_context: Some(Box::new(Tier {
                    above_prompt_tokens: 70_000,
                    price: ModelPrice {
                        input: 1.0,
                        ..ModelPrice::default()
                    },
                })),
                ..ModelPrice::default()
            },
            based_on: None,
        },
    );
    settings.prices.insert(
        "local".to_string(),
        PriceOverride::Custom {
            price: ModelPrice {
                input: 10.0,
                long_context: Some(Box::new(Tier {
                    above_prompt_tokens: 50_000,
                    price: ModelPrice {
                        input: 10.0,
                        ..ModelPrice::default()
                    },
                })),
                ..ModelPrice::default()
            },
            based_on: None,
        },
    );
    settings
        .prices
        .insert("gpt-a".to_string(), settings.prices["own"].clone());
    table.set_price_settings(settings);
    let tiers = table.tiers();
    assert_eq!(tiers.get("gpt-a"), Some(&70_000));
    assert_eq!(tiers.get("gpt-b"), Some(&50_000));
}

#[test]
fn a_group_without_a_threshold_strips_the_member_builtin_threshold() {
    let mut table = table();
    table.set_price_settings(local_group());
    let tiers = table.tiers();
    assert_eq!(tiers.get("gpt-b"), None, "gpt-b has a builtin tier");
}

#[test]
fn a_group_name_is_never_shortened() {
    let mut table = PriceTable::embedded();
    table.set_price_settings(grouped(&[("sonnet-local", &["m"])]));
    assert_eq!(crate::model_name::model_label(&table, "m"), "sonnet-local");
    assert_eq!(crate::model_name::model_label(&table, "other"), "other");
}

#[test]
fn invalid_group_names_own_no_member() {
    let mut table = table();
    table.set_price_settings(grouped(&[("", &["m"]), ("a/b", &["n"]), ("ok", &["o"])]));
    assert_eq!(table.group_of("m"), None, "an empty name owns nothing");
    assert_eq!(table.group_of("n"), None, "a slashed name owns nothing");
    assert_eq!(table.group_of("o"), Some("ok"));
}

#[test]
fn a_group_of_only_broken_members_has_no_name() {
    let mut table = table();
    table.set_price_settings(grouped(&[("g", &["", "free-model"])]));
    assert_eq!(table.group_names().count(), 0);
    assert!(table.group_members("g").next().is_none());
}

#[test]
fn a_broken_member_leaves_the_rest_priced() {
    let mut table = table();
    let mut settings = local_group();
    settings
        .groups
        .get_mut("local")
        .unwrap()
        .extend(["".to_string(), "free-model".to_string()]);
    table.set_price_settings(settings);
    let (price, source) = priced(table.lookup("gpt-a", &TokenUsage::default()));
    assert_eq!(price.input, 10.0);
    assert_eq!(source, PriceSource::Override);
    assert_eq!(table.group_of("gpt-b"), Some("local"));
}

#[test]
fn group_names_are_offered_models() {
    let mut table = table();
    table.set_price_settings(grouped(&[("local", &["gpt-a"])]));
    let offered = table.offered_models(Vec::<String>::new());
    assert!(offered.contains("local"), "{offered:?}");
}

#[test]
fn suggested_group_names_table() {
    let cases: &[(&[&str], &str)] = &[
        (&["qwen3:32b-q4_k_m", "qwen3:32b-q8_0"], "qwen3-32b"),
        (
            &["ollama/qwen3:32b-q4_k_m", "lmstudio/qwen3-32b-awq"],
            "qwen3-32b",
        ),
        (&["qwen3:32b-q4", "qwen3:32b-q4_k_m"], "qwen3-32b"),
        (&["foo", "foo"], "foo"),
        (&["model-a", "model-b"], "model"),
        (&["alpha-x", "beta-y"], "alpha-x"),
        (&["qwen3:32b-q4_k_m"], "qwen3-32b"),
        (&[], ""),
    ];
    for (members, expected) in cases {
        let owned: Vec<String> = members.iter().map(|id| id.to_string()).collect();
        assert_eq!(suggest_group_name(&owned), *expected, "{members:?}");
    }
}

#[test]
fn a_group_linked_to_its_own_member_resolves_to_no_price() {
    let mut table = table();
    let mut settings = grouped(&[("g", &["m1", "m2"])]);
    settings.prices.insert(
        "g".to_string(),
        PriceOverride::Linked {
            model: "m2".to_string(),
        },
    );
    table.set_price_settings(settings);
    for model in ["g", "m1", "m2"] {
        assert!(
            matches!(
                table.lookup(model, &TokenUsage::default()),
                PriceLookup::Unknown
            ),
            "{model} must end the loop with no price"
        );
    }
}

#[test]
fn the_settings_a_table_reports_rebuild_the_same_table() {
    let mut settings = local_group();
    settings.groups.extend(
        grouped(&[
            ("bad/name", &["m1"]),
            ("other", &["m2", "gpt-a", "local", "free-model"]),
        ])
        .groups,
    );
    let mut original = table();
    original.set_price_settings(settings);

    let reported = original.price_settings();
    let mut rebuilt = table();
    rebuilt.set_price_settings(reported.clone());

    assert_eq!(
        reported.groups,
        grouped(&[("local", &["gpt-a", "gpt-b"]), ("other", &["m2"])]).groups
    );
    assert_eq!(reported.prices, local_group().prices);
    assert_eq!(rebuilt.overrides, original.overrides);
    assert_eq!(rebuilt.groups, original.groups);
}
