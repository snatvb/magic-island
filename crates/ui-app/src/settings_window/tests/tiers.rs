use super::*;

#[test]
fn the_price_line_says_when_a_second_tier_applies() {
    let rows = rows_for(&["claude-haiku-5-5", "claude-opus-5"]);
    let line = |model: &str| {
        rows.iter()
            .find(|row| row.model == model)
            .expect("the row")
            .builtin
            .clone()
    };
    assert_eq!(
        line("claude-haiku-5-5"),
        "Built-in: $0.1 input · $0.5 output · long context above 100k"
    );
    assert!(!line("claude-opus-5").contains("long context"));
    let tiered = ModelPrice {
        long_context: Some(Box::new(Tier {
            above_prompt_tokens: 150_000,
            price: price(0.4, 2.4, 0.04, 0.6, 1.2),
        })),
        ..price(0.1, 0.4, 0.01, 0.125, 0.2)
    };
    assert_eq!(
        own_price_text(&tiered),
        "My price: $0.1 input · $0.4 output · long context above 150k"
    );
}

#[test]
fn a_tiered_built_in_model_shows_the_tier_switch_on_and_read_only() {
    let rows = rows_for(&["claude-haiku-5-5", "claude-opus-5"]);
    let haiku = rows
        .iter()
        .find(|row| row.model == "claude-haiku-5-5")
        .expect("the haiku row");
    assert!(haiku.long_context);
    assert_eq!(haiku.tier_threshold, "100000");
    assert_eq!(haiku.tier_fields, ["0.5", "2.5", "0.05", "0.625", "1"]);
    let view = row_view(
        haiku,
        "",
        false,
        &PriceTable::embedded(),
        &PriceTable::embedded(),
    );
    assert_eq!(
        view.source,
        PriceSource::BuiltIn,
        "without Custom the built-in tier applies silently, no Long context row"
    );
    assert!(view.long_context);
    let opus = rows
        .iter()
        .find(|row| row.model == "claude-opus-5")
        .expect("the opus row");
    assert!(!opus.long_context);
    assert_eq!(opus.tier_threshold, "200000");
    assert_eq!(opus.tier_fields, [""; FIELDS]);
    assert_eq!(
        row_view(
            opus,
            "",
            false,
            &PriceTable::embedded(),
            &PriceTable::embedded()
        )
        .source,
        PriceSource::BuiltIn
    );
}

#[test]
fn an_overridden_tier_shows_the_own_values_editable_and_not_the_built_in_ones() {
    let overrides = BTreeMap::from([(
        "claude-haiku-5-5".to_string(),
        ModelPrice {
            long_context: Some(Box::new(Tier {
                above_prompt_tokens: 150_000,
                price: price(0.4, 2.4, 0.04, 0.6, 1.2),
            })),
            ..price(0.1, 0.4, 0.01, 0.125, 0.2)
        }
        .into(),
    )]);
    let rows = price_rows(
        &seen(&["claude-haiku-5-5"]),
        &price_settings(overrides.clone()),
        &PriceTable::embedded(),
        &BTreeSet::new(),
    );
    assert!(rows[0].long_context);
    assert_eq!(rows[0].tier_threshold, "150000");
    assert_eq!(rows[0].tier_fields, ["0.4", "2.4", "0.04", "0.6", "1.2"]);
    let view = row_view(
        &rows[0],
        "",
        false,
        &PriceTable::embedded(),
        &PriceTable::embedded(),
    );
    assert_eq!(view.source, PriceSource::Custom);
}

#[test]
fn a_custom_price_without_a_tier_offers_the_switch_off_prefilled_with_the_built_in_tier() {
    let overrides = BTreeMap::from([(
        "claude-haiku-5-5".to_string(),
        price(0.1, 0.4, 0.01, 0.125, 0.2).into(),
    )]);
    let rows = price_rows(
        &seen(&["claude-haiku-5-5"]),
        &price_settings(overrides.clone()),
        &PriceTable::embedded(),
        &BTreeSet::new(),
    );
    assert!(!rows[0].long_context);
    assert_eq!(rows[0].tier_threshold, "100000");
    assert_eq!(rows[0].tier_fields, ["0.5", "2.5", "0.05", "0.625", "1"]);
    let view = row_view(
        &rows[0],
        "",
        false,
        &PriceTable::embedded(),
        &PriceTable::embedded(),
    );
    assert_eq!(view.source, PriceSource::Custom);
    assert!(!view.long_context);
}

#[test]
fn switching_the_tier_on_collects_the_tier_with_the_typed_values() {
    let mut row = row_with("gateway/x", true, ["1"; FIELDS]);
    row.long_context = true;
    row.tier_threshold = "150000".to_string();
    row.tier_fields = ["3", "9", "0.3", "3.75", "6"].map(String::from);
    let collected = collect_changes(&[row], &BTreeMap::new(), &PriceTable::embedded());
    let saved = collected.changes["gateway/x"]
        .as_ref()
        .expect("a tier must reach the saved price");
    let PriceOverride::Custom {
        price: saved_price, ..
    } = saved
    else {
        panic!("a tier must reach the saved price as a custom one");
    };
    let tier = saved_price
        .long_context
        .as_deref()
        .expect("the collected tier");
    assert_eq!(tier.above_prompt_tokens, 150_000);
    assert_eq!(tier.price, price(3.0, 9.0, 0.3, 3.75, 6.0));
    assert_eq!(collected.errors, vec![String::new()]);
}

#[test]
fn touching_a_row_without_changing_the_tier_produces_no_change() {
    let stored = ModelPrice {
        long_context: Some(Box::new(Tier {
            above_prompt_tokens: 200_000,
            price: price(0.05, 0.1, 0.025, 0.0625, 0.2),
        })),
        ..price(1.0, 2.0, 0.25, 0.5, 1.0)
    };
    let base = BTreeMap::from([("gateway/x".to_string(), stored.into())]);
    let mut row = row_with("gateway/x", true, ["1", "2", "0.25", "0.5", "1"]);
    row.long_context = true;
    row.tier_threshold = "200000".to_string();
    row.tier_fields = ["0.05", "0.1", "0.025", "0.0625", "0.2"].map(String::from);
    let collected = collect_changes(&[row], &base, &PriceTable::embedded());
    assert!(
        collected.changes.is_empty(),
        "untouched tier text was rewritten: {:?}",
        collected.changes
    );
}

#[test]
fn switching_the_tier_off_collects_a_price_without_the_tier() {
    let stored = ModelPrice {
        long_context: Some(Box::new(Tier {
            above_prompt_tokens: 200_000,
            price: price(3.0, 9.0, 0.3, 3.75, 6.0),
        })),
        ..price(1.0, 2.0, 0.25, 0.5, 1.0)
    };
    let base = BTreeMap::from([("gateway/x".to_string(), stored.into())]);
    let mut row = row_with("gateway/x", true, ["1", "2", "0.25", "0.5", "1"]);
    row.long_context = false;
    let collected = collect_changes(&[row], &base, &PriceTable::embedded());
    let saved = collected.changes["gateway/x"]
        .as_ref()
        .expect("switching the tier off must be a change");
    let PriceOverride::Custom {
        price: saved_price, ..
    } = saved
    else {
        panic!("switching the tier off must keep a custom price");
    };
    assert!(
        saved_price.long_context.is_none(),
        "the tier survived the switch-off"
    );
}

#[test]
fn an_added_all_zero_row_with_the_tier_on_is_still_saved() {
    let mut row = row_with("gateway/x", true, ["0"; FIELDS]);
    row.added = true;
    row.long_context = true;
    let collected = collect_changes(&[row], &BTreeMap::new(), &PriceTable::embedded());
    assert!(
        collected.changes.contains_key("gateway/x"),
        "a switched-on tier on an otherwise empty new row was dropped"
    );
}

#[test]
fn a_bad_tier_threshold_names_the_threshold_and_keeps_the_last_valid_price() {
    let base = BTreeMap::from([(
        "gateway/x".to_string(),
        price(1.0, 2.0, 0.25, 0.5, 1.0).into(),
    )]);
    let mut row = row_with("gateway/x", true, ["1", "2", "0.25", "0.5", "1"]);
    row.long_context = true;
    row.tier_threshold = "lots".to_string();
    let collected = collect_changes(&[row], &base, &PriceTable::embedded());
    assert!(collected.changes.is_empty());
    assert_eq!(
        collected.errors,
        vec![
            "Long context threshold: not a whole number; the last valid price stays in use"
                .to_string()
        ]
    );
}

#[test]
fn switching_long_context_on_saves_the_tier_with_the_default_threshold() {
    let scratch = Scratch::new("tier-on");
    let path = scratch.file("session_filters = []\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &["gateway/team-model"]);
    panel.rebuild();
    let index = row_of(&panel, "gateway/team-model");
    panel.choose_source(index as i32, PriceSource::Custom);
    panel.tier_toggle(index as i32, true);
    let saved = prices_on_disk(&path);
    let tier = custom_price(&saved["gateway/team-model"])
        .long_context
        .as_deref()
        .expect("the tier is on disk");
    assert_eq!(tier.above_prompt_tokens, DEFAULT_TIER_THRESHOLD);
    assert_eq!(tier.price, ModelPrice::default());
    assert!(panel.views.row_data(index).unwrap().long_context);
}

#[test]
fn editing_the_tier_fields_saves_the_typed_threshold_and_prices() {
    let scratch = Scratch::new("tier-fields");
    let path = scratch.file("session_filters = []\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &["gateway/team-model"]);
    panel.rebuild();
    let index = row_of(&panel, "gateway/team-model");
    panel.choose_source(index as i32, PriceSource::Custom);
    panel.tier_toggle(index as i32, true);
    panel.tier_edit(index as i32, 0, "150000".to_string());
    panel.tier_edit(index as i32, 1, "3".to_string());
    panel.tier_edit(index as i32, 5, "6".to_string());
    panel.pending.stop();
    panel.autosave();
    let saved = prices_on_disk(&path);
    let tier = custom_price(&saved["gateway/team-model"])
        .long_context
        .as_deref()
        .expect("the typed tier is on disk");
    assert_eq!(tier.above_prompt_tokens, 150_000);
    assert_eq!(tier.price.input, 3.0);
    assert_eq!(tier.price.cache_write_1h, Some(6.0));
    assert_eq!(panel.status.borrow().0, "✓ Saved");
}

#[test]
fn switching_long_context_off_removes_the_tier_from_the_file() {
    let scratch = Scratch::new("tier-off");
    let path = scratch.file(
        "[prices.\"gateway/team-model\"]\ninput = 1.0\noutput = 2.0\ncache_read = 0.0\ncache_write_5m = 0.0\ncache_write_1h = 0.0\n\n[prices.\"gateway/team-model\".long_context]\nabove_prompt_tokens = 200000\ninput = 3.0\noutput = 9.0\ncache_read = 0.0\ncache_write_5m = 0.0\ncache_write_1h = 0.0\n",
    );
    let (panel, _events) = started_island(&path, Some(path.clone()), &["gateway/team-model"]);
    panel.rebuild();
    let index = row_of(&panel, "gateway/team-model");
    assert!(panel.rows.borrow()[index].long_context);
    panel.tier_toggle(index as i32, false);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(
        !text.contains("long_context"),
        "the tier table survived the switch-off: {text}"
    );
    assert_eq!(
        prices_on_disk(&path)["gateway/team-model"],
        ModelPrice {
            input: 1.0,
            output: 2.0,
            ..Default::default()
        }
        .into()
    );
}

#[test]
fn touching_the_read_only_built_in_tier_of_an_untouched_row_saves_nothing() {
    let scratch = Scratch::new("tier-readonly");
    let path = scratch.file("session_filters = []\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-haiku-5-5"]);
    panel.rebuild();
    let index = row_of(&panel, "claude-haiku-5-5");
    panel.tier_edit(index as i32, 1, "9".to_string());
    panel.tier_toggle(index as i32, false);
    panel.pending.stop();
    panel.autosave();
    assert!(
        prices_on_disk(&path).is_empty(),
        "a row whose My price is off saved a price: {}",
        std::fs::read_to_string(&path).unwrap()
    );
}

#[test]
fn the_window_tier_callbacks_reach_the_panel_and_the_view() {
    magic_island_ui_kit::test_platform::install();
    let scratch = Scratch::new("tier-window");
    let path = scratch.file("session_filters = []\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &["gateway/team-model"]);
    let window = AppWindow::new().expect("settings window on the software platform");
    window.set_page(Page::Prices);
    panel.attach(&window);
    panel.rebuild();
    let index = row_of(&panel, "gateway/team-model");
    state(&window).invoke_source_chosen(index as i32, 1);
    state(&window).invoke_tier_toggled(index as i32, true);
    state(&window).invoke_tier_field_edited(index as i32, 0, "150000".into());
    panel.flush_pending();
    assert!(panel.views.row_data(index).unwrap().long_context);
    let saved = prices_on_disk(&path);
    let tier = custom_price(&saved["gateway/team-model"])
        .long_context
        .as_deref()
        .expect("the callback-typed tier is on disk");
    assert_eq!(tier.above_prompt_tokens, 150_000);
}
