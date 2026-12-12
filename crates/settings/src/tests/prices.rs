use super::*;

fn one_change() -> BTreeMap<String, Option<ModelPrice>> {
    BTreeMap::from([("my-model".to_string(), Some(price(1.0, 2.0, 0.1, 0.0, 0.0)))])
}

fn flat(value: f64) -> ModelPrice {
    price(value, value, value, value, value)
}

#[test]
fn with_price_changes_on_empty_text_writes_the_price() {
    let text = with_price_changes("", &one_change()).expect("empty text is valid");
    let settings = Settings::from_toml(&text).unwrap();
    assert_eq!(settings.prices["my-model"], price(1.0, 2.0, 0.1, 0.0, 0.0));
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
    assert_eq!(settings.prices["my-model"], price(1.0, 2.0, 0.1, 0.0, 0.0));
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
        price(0.01875, 2.0, 0.1, 0.0, 0.0)
    );
    assert_eq!(
        settings.prices["<synthetic>"],
        price(1.0, 0.0, 0.0, 0.0, 0.0)
    );
    assert_eq!(settings.prices["my-model"], price(1.0, 2.0, 0.1, 0.0, 0.0));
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
    assert_eq!(settings.prices["my-model"], price(1.0, 2.0, 0.1, 0.0, 0.0));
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
    let changes: BTreeMap<String, Option<ModelPrice>> = ids
        .iter()
        .enumerate()
        .map(|(index, id)| (id.to_string(), Some(flat(index as f64 + 0.5))))
        .collect();
    let text = with_price_changes("session_filters = []\n", &changes).expect("a valid file");
    let back = Settings::from_toml(&text).expect("the rewrite parses");
    let written: BTreeMap<String, ModelPrice> = changes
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
    assert_eq!(settings.prices["m"], tiered_price());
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
        &BTreeMap::from([("m".to_string(), Some(tiered_price()))]),
    )
    .expect("a valid file has a rewrite");
    assert!(saved.contains("[prices.m.long_context]"), "{saved}");
    assert!(saved.contains("above_prompt_tokens = 200000"), "{saved}");
    let back = Settings::from_toml(&saved).expect("the tiered file reads back");
    assert_eq!(back.prices["m"], tiered_price());
    let removed = with_price_changes(
        &saved,
        &BTreeMap::from([("m".to_string(), Some(price(1.0, 2.0, 0.1, 1.25, 2.0)))]),
    )
    .expect("a valid file has a rewrite");
    assert!(!removed.contains("long_context"), "{removed}");
    let back = Settings::from_toml(&removed).expect("the untiered file reads back");
    assert_eq!(back.prices["m"], price(1.0, 2.0, 0.1, 1.25, 2.0));
}
