use super::*;
use magic_island_pricing::PriceOverride;

fn one_change() -> BTreeMap<String, Option<PriceOverride>> {
    BTreeMap::from([(
        "my-model".to_string(),
        Some(price(1.0, 2.0, 0.1, 0.0, 0.0).into()),
    )])
}

fn flat(value: f64) -> ModelPrice {
    price(value, value, value, value, value)
}

#[test]
fn the_cache_zero_migration_runs_once_and_only_touches_zeros() {
    let rows = [
        (
            "old file with forced zeros",
            "[prices.\"m\"]\ninput = 1.0\ncache_read = 0.0\ncache_write_5m = 0.0\ncache_write_1h = 0.0\n",
            ModelPrice {
                input: 1.0,
                ..Default::default()
            },
        ),
        (
            "old file with a forced zero in the long-context tier",
            "[prices.\"m\"]\ninput = 1.0\n[prices.\"m\".long_context]\nabove_prompt_tokens = 200000\ninput = 2.0\ncache_read = 0.0\n",
            ModelPrice {
                input: 1.0,
                long_context: Some(Box::new(Tier {
                    above_prompt_tokens: 200_000,
                    price: ModelPrice {
                        input: 2.0,
                        ..Default::default()
                    },
                })),
                ..Default::default()
            },
        ),
        (
            "old file with an integer zero is free as well",
            "[prices.\"m\"]\ninput = 1.0\ncache_read = 0\n",
            ModelPrice {
                input: 1.0,
                ..Default::default()
            },
        ),
        (
            "a marked file keeps an explicit zero as free",
            "cache_zero_migrated = true\n[prices.\"m\"]\ninput = 1.0\ncache_read = 0.0\ncache_write_5m = 0.0\n",
            ModelPrice {
                input: 1.0,
                cache_read: Some(0.0),
                cache_write_5m: Some(0.0),
                ..Default::default()
            },
        ),
        (
            "a non-zero cache rate is untouched",
            "[prices.\"m\"]\ninput = 1.0\ncache_read = 0.5\ncache_write_5m = 1.25\n",
            ModelPrice {
                input: 1.0,
                cache_read: Some(0.5),
                cache_write_5m: Some(1.25),
                ..Default::default()
            },
        ),
    ];
    let old_text = rows[0].1;
    for (name, text, expected) in rows {
        let settings = Settings::from_toml(text).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(
            settings.prices["m"].as_custom().unwrap(),
            &expected,
            "{name}"
        );
        assert!(settings.cache_zero_migrated, "{name}: gains the marker");
    }
    let old = Settings::from_toml(old_text).unwrap();
    let written = old.to_toml();
    assert!(
        written.contains("cache_zero_migrated = true"),
        "MARKER: {written}"
    );
    assert!(!written.contains("cache_read ="), "NOCACHE: {written}");
    let reloaded = Settings::from_toml(&written).unwrap();
    assert_eq!(reloaded.prices["m"], old.prices["m"]);
}

#[test]
fn with_price_changes_on_empty_text_writes_the_price() {
    let text = with_price_changes("", &one_change()).expect("empty text is valid");
    let settings = Settings::from_toml(&text).unwrap();
    assert_eq!(
        settings.prices["my-model"],
        price(1.0, 2.0, 0.1, 0.0, 0.0).into()
    );
}

#[test]
fn with_price_changes_keeps_the_position_and_keys_this_version_does_not_know() {
    let text = with_price_changes(
        "[position]\nmonitor = \"\\\\\\\\.\\\\DISPLAY2\"\nstart_hidden = true\n",
        &one_change(),
    )
    .expect("a valid file has a rewrite");
    let settings = Settings::from_toml(&text).unwrap();
    assert_eq!(
        settings.position,
        Position {
            monitor: Some("\\\\.\\DISPLAY2".to_string()),
            placement: Placement::Snapped {
                anchor: Anchor::TopCenter
            },
        }
    );
    assert!(text.contains("start_hidden = true"), "{text}");
    assert_eq!(
        settings.prices["my-model"],
        price(1.0, 2.0, 0.1, 0.0, 0.0).into()
    );
}

#[test]
fn with_price_changes_keeps_models_and_values_it_was_not_asked_about() {
    let text = with_price_changes(
        "[prices.\"hand-model\"]\ninput = 0.01875\noutput = 2.0\ncache_read = 0.1\ncache_write_5m = 0.0\ncache_write_1h = 0.0\n[prices.\"<synthetic>\"]\ninput = 1.0\n",
        &one_change(),
    )
    .expect("a valid file has a rewrite");
    let settings = Settings::from_toml(&text).unwrap();
    assert_eq!(
        settings.prices["hand-model"],
        ModelPrice {
            input: 0.01875,
            output: 2.0,
            cache_read: Some(0.1),
            ..Default::default()
        }
        .into()
    );
    assert_eq!(
        settings.prices["<synthetic>"],
        ModelPrice {
            input: 1.0,
            ..Default::default()
        }
        .into()
    );
    assert_eq!(
        settings.prices["my-model"],
        price(1.0, 2.0, 0.1, 0.0, 0.0).into()
    );
    assert!(text.contains("input = 0.01875"), "{text}");
}

#[test]
fn with_price_changes_keeps_an_unknown_field_inside_a_changed_model() {
    let text = with_price_changes(
        "[prices.\"my-model\"]\ninput = 9.0\nbatch_discount = 0.5\n",
        &one_change(),
    )
    .expect("a valid file has a rewrite");
    assert!(text.contains("batch_discount = 0.5"), "{text}");
    let settings = Settings::from_toml(&text).unwrap();
    assert_eq!(
        settings.prices["my-model"],
        price(1.0, 2.0, 0.1, 0.0, 0.0).into()
    );
}

#[test]
fn with_price_changes_removes_only_the_named_model() {
    let changes = BTreeMap::from([("gone".to_string(), None)]);
    let text = with_price_changes(
        "[prices.\"gone\"]\ninput = 1.0\n[prices.\"kept\"]\ninput = 2.0\n",
        &changes,
    )
    .expect("a valid file has a rewrite");
    let settings = Settings::from_toml(&text).unwrap();
    assert_eq!(settings.prices.keys().collect::<Vec<_>>(), vec!["kept"]);
}

#[test]
fn with_price_changes_removes_the_prices_key_with_the_last_model() {
    let changes = BTreeMap::from([("a".to_string(), None)]);
    let text = with_price_changes(
        "session_filters = [\"-x-\"]\n[prices.\"a\"]\ninput = 1.0\n",
        &changes,
    )
    .expect("a valid file has a rewrite");
    assert!(!text.contains("prices"), "{text}");
    assert!(text.contains("session_filters"), "{text}");
}

#[test]
fn with_price_changes_refuses_a_prices_key_of_the_wrong_type() {
    assert_eq!(with_price_changes("prices = 5\n", &BTreeMap::new()), None);
    assert_eq!(
        with_price_changes("[prices.m]\ninput = \"x\"\n", &BTreeMap::new()),
        None
    );
}

#[test]
fn with_price_changes_refuses_a_half_typed_file() {
    assert_eq!(with_price_changes("[prices.x\n", &one_change()), None);
}

#[test]
fn with_price_changes_round_trips_awkward_model_ids() {
    let ids = [
        "claude-3.5-sonnet",
        "a.b.c",
        "quote\"inside",
        "back\\slash",
        "модель-7",
        "emoji-🦀",
        "",
        "line\nbreak",
        "[x]",
        "prices",
        "tab\there",
        "<synthetic>",
    ];
    let changes: BTreeMap<String, Option<PriceOverride>> = ids
        .iter()
        .enumerate()
        .map(|(index, id)| (id.to_string(), Some(flat(index as f64 + 0.5).into())))
        .collect();
    let text = with_price_changes("session_filters = []\n", &changes).expect("a valid file");
    let back = Settings::from_toml(&text).expect("the rewrite parses");
    let written: BTreeMap<String, PriceOverride> = changes
        .iter()
        .map(|(model, change)| (model.clone(), change.clone().expect("a price")))
        .collect();
    assert_eq!(back.prices, written, "{text}");
    assert_eq!(back.session_filters, Vec::<String>::new());
}

#[test]
fn a_user_price_with_a_long_context_tier_round_trips_through_the_file() {
    let text = "[prices.\"m\"]\ninput = 1.0\noutput = 2.0\ncache_read = 0.1\ncache_write_5m = 1.25\ncache_write_1h = 2.0\n\n[prices.\"m\".long_context]\nabove_prompt_tokens = 200000\ninput = 3.0\noutput = 9.0\ncache_read = 0.3\ncache_write_5m = 3.75\ncache_write_1h = 6.0\n";
    let settings = Settings::from_toml(text)
        .unwrap_or_else(|error| panic!("a tiered price must load: {error}"));
    assert_eq!(settings.prices["m"], tiered_price().into());
    let written = settings.to_toml();
    assert_eq!(
        Settings::from_toml(&written).unwrap(),
        settings,
        "{written}"
    );
    assert!(
        !sample().to_toml().contains("long_context"),
        "a price without a tier must not write a tier table: {}",
        sample().to_toml()
    );
}

#[test]
fn with_price_changes_writes_the_tier_table_and_removes_it_with_the_price_s_none() {
    let saved = with_price_changes(
        "[prices.\"m\"]\ninput = 1.0\n",
        &BTreeMap::from([("m".to_string(), Some(tiered_price().into()))]),
    )
    .expect("a valid file has a rewrite");
    assert!(saved.contains("[prices.m.long_context]"), "{saved}");
    assert!(saved.contains("above_prompt_tokens = 200000"), "{saved}");
    let back = Settings::from_toml(&saved).expect("the tiered file reads back");
    assert_eq!(back.prices["m"], tiered_price().into());
    let removed = with_price_changes(
        &saved,
        &BTreeMap::from([(
            "m".to_string(),
            Some(price(1.0, 2.0, 0.1, 1.25, 2.0).into()),
        )]),
    )
    .expect("a valid file has a rewrite");
    assert!(!removed.contains("long_context"), "{removed}");
    let back = Settings::from_toml(&removed).expect("the untiered file reads back");
    assert_eq!(back.prices["m"], price(1.0, 2.0, 0.1, 1.25, 2.0).into());
}

#[test]
fn a_linked_price_round_trips_through_the_file() {
    let text = "[prices.\"local/qwen\"]\nsame_as = \"claude-haiku-5-5\"\n";
    let settings = Settings::from_toml(text).unwrap();
    assert_eq!(
        settings.prices["local/qwen"],
        PriceOverride::Linked {
            model: "claude-haiku-5-5".to_string()
        }
    );
    let written = settings.to_toml();
    assert!(
        written.contains("same_as = \"claude-haiku-5-5\""),
        "{written}"
    );
    assert_eq!(Settings::from_toml(&written).unwrap(), settings);
}

#[test]
fn a_custom_copy_with_based_on_round_trips() {
    let text = "[prices.\"local/qwen\"]\ninput = 0.06\noutput = 0.36\ncache_read = 0.005\ncache_write_5m = 0.0\ncache_write_1h = 0.0\nbased_on = \"claude-haiku-5-5\"\n";
    let settings = Settings::from_toml(text).unwrap();
    assert_eq!(
        settings.prices["local/qwen"],
        PriceOverride::Custom {
            price: ModelPrice {
                input: 0.06,
                output: 0.36,
                cache_read: Some(0.005),
                ..Default::default()
            },
            based_on: Some("claude-haiku-5-5".to_string()),
        }
    );
    let written = settings.to_toml();
    assert!(
        written.contains("based_on = \"claude-haiku-5-5\""),
        "{written}"
    );
    assert_eq!(Settings::from_toml(&written).unwrap(), settings);
}

#[test]
fn a_custom_without_origin_writes_no_based_on_and_no_same_as() {
    let written = with_price_changes(
        "",
        &BTreeMap::from([("m".to_string(), Some(price(1.0, 2.0, 0.0, 0.0, 0.0).into()))]),
    )
    .unwrap();
    assert!(!written.contains("based_on"), "{written}");
    assert!(!written.contains("same_as"), "{written}");
    assert!(written.contains("input = 1.0"), "{written}");
}

#[test]
fn an_old_file_loads_as_a_custom_price_without_origin() {
    let settings =
        Settings::from_toml("[prices.\"my-model\"]\ninput = 1.0\noutput = 2.0\ncache_read = 0.1\n")
            .unwrap();
    assert_eq!(
        settings.prices["my-model"],
        PriceOverride::Custom {
            price: ModelPrice {
                input: 1.0,
                output: 2.0,
                cache_read: Some(0.1),
                ..Default::default()
            },
            based_on: None,
        }
    );
}

#[test]
fn same_as_wins_over_number_keys_and_they_are_dropped_on_write() {
    let text = "[prices.\"m\"]\nsame_as = \"x\"\ninput = 1.0\noutput = 2.0\n";
    let settings = Settings::from_toml(text).unwrap();
    assert_eq!(
        settings.prices["m"],
        PriceOverride::Linked {
            model: "x".to_string()
        }
    );
    let written = with_price_changes(
        text,
        &BTreeMap::from([(
            "m".to_string(),
            Some(PriceOverride::Linked {
                model: "x".to_string(),
            }),
        )]),
    )
    .unwrap();
    assert!(!written.contains("input"), "{written}");
    assert!(!written.contains("output"), "{written}");
    assert!(written.contains("same_as = \"x\""), "{written}");
}

#[test]
fn switching_an_entry_from_custom_to_linked_removes_the_number_keys() {
    let text = "[prices.\"m\"]\ninput = 1.0\noutput = 2.0\nbased_on = \"x\"\n\n[prices.\"m\".long_context]\nabove_prompt_tokens = 100000\ninput = 3.0\n";
    let written = with_price_changes(
        text,
        &BTreeMap::from([(
            "m".to_string(),
            Some(PriceOverride::Linked {
                model: "y".to_string(),
            }),
        )]),
    )
    .unwrap();
    assert!(!written.contains("input"), "{written}");
    assert!(!written.contains("output"), "{written}");
    assert!(!written.contains("based_on"), "{written}");
    assert!(!written.contains("long_context"), "{written}");
    assert!(written.contains("same_as = \"y\""), "{written}");
}

#[test]
fn switching_an_entry_from_linked_to_custom_removes_same_as() {
    let written = with_price_changes(
        "[prices.\"m\"]\nsame_as = \"x\"\n",
        &BTreeMap::from([("m".to_string(), Some(price(1.0, 2.0, 0.0, 0.0, 0.0).into()))]),
    )
    .unwrap();
    assert!(!written.contains("same_as"), "{written}");
    assert!(written.contains("input = 1.0"), "{written}");
    let back = Settings::from_toml(&written).unwrap();
    assert_eq!(back.prices["m"], price(1.0, 2.0, 0.0, 0.0, 0.0).into());
}

#[test]
fn a_linked_entry_keeps_unknown_keys() {
    let written = with_price_changes(
        "[prices.\"m\"]\nsame_as = \"x\"\nbatch_discount = 0.5\n",
        &BTreeMap::from([(
            "m".to_string(),
            Some(PriceOverride::Linked {
                model: "x".to_string(),
            }),
        )]),
    )
    .unwrap();
    assert!(written.contains("batch_discount = 0.5"), "{written}");
    assert!(written.contains("same_as = \"x\""), "{written}");
}

#[test]
fn an_empty_same_as_is_a_settings_error() {
    assert!(Settings::from_toml("[prices.\"m\"]\nsame_as = \"\"\n").is_err());
}

#[test]
fn an_empty_based_on_is_a_settings_error() {
    assert!(Settings::from_toml("[prices.\"m\"]\ninput = 1.0\nbased_on = \"\"\n").is_err());
}

#[test]
fn based_on_without_numbers_loads_an_all_zero_custom_price() {
    let settings = Settings::from_toml("[prices.\"m\"]\nbased_on = \"x\"\n").unwrap();
    assert_eq!(
        settings.prices["m"],
        PriceOverride::Custom {
            price: ModelPrice::default(),
            based_on: Some("x".to_string()),
        }
    );
}

#[test]
fn a_same_as_pointing_at_an_unknown_model_loads() {
    let settings = Settings::from_toml("[prices.\"m\"]\nsame_as = \"gone-model\"\n").unwrap();
    assert_eq!(
        settings.prices["m"],
        PriceOverride::Linked {
            model: "gone-model".to_string()
        }
    );
}

#[test]
fn a_custom_tier_keeps_unknown_keys_inside_its_table() {
    let text = "[prices.\"m\"]\ninput = 1.0\n\n[prices.\"m\".long_context]\nabove_prompt_tokens = 200000\ninput = 3.0\nbatch = 0.5\n";
    let written = with_price_changes(
        text,
        &BTreeMap::from([("m".to_string(), Some(tiered_price().into()))]),
    )
    .unwrap();
    assert!(written.contains("batch = 0.5"), "{written}");
}
