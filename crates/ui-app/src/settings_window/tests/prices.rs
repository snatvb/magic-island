use super::*;

#[test]
fn an_exact_model_shows_its_built_in_price_and_starts_from_it() {
    let rows = rows_for(&["claude-opus-5", "<synthetic>"]);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].model, "claude-opus-5");
    assert_eq!(rows[0].builtin, "Built-in: $5 input · $25 output");
    assert!(!rows[0].unpriced);
    assert_eq!(rows[0].source, Source::BuiltIn);
    assert_eq!(rows[0].fields, ["5", "25", "0.5", "6.25", "10"]);
}

#[test]
fn a_family_only_model_names_the_family_it_is_priced_as() {
    let rows = rows_for(&["claude-opus-9-test"]);
    assert_eq!(
        rows[0].builtin,
        "Built-in, priced as opus: $4 input · $20 output"
    );
    assert!(!rows[0].unpriced);
}

#[test]
fn an_unknown_model_is_marked_and_starts_from_zero() {
    let rows = price_rows(
        &seen(&["qwen3.8-flash-next"]),
        &PriceSettings::default(),
        &PriceTable::embedded(),
        &BTreeSet::new(),
    );
    assert_eq!(rows[0].builtin, "Not in the built-in table, counted as $0");
    assert!(rows[0].unpriced);
    assert_eq!(rows[0].source, Source::BuiltIn);
    assert_eq!(rows[0].fields, [""; FIELDS]);
}

#[test]
fn a_model_the_agent_prices_itself_says_so_and_stays_with_the_priced_rows() {
    let rows = price_rows(
        &seen(&["claude-opus-5-5", "gateway/qwen3.8-flash-next"]),
        &PriceSettings::default(),
        &PriceTable::embedded(),
        &seen(&["gateway/qwen3.8-flash-next"]),
    );
    let models: Vec<&str> = rows.iter().map(|row| row.model.as_str()).collect();
    assert_eq!(models, ["claude-opus-5-5", "gateway/qwen3.8-flash-next"]);
    assert_eq!(rows[1].builtin, "Priced by the agent that ran it");
    assert!(!rows[1].unpriced);
    assert_eq!(rows[1].fields, [""; FIELDS]);
}

#[test]
fn a_model_no_agent_priced_goes_first_and_says_it_counts_as_zero() {
    let rows = price_rows(
        &seen(&["claude-opus-5-5", "gateway/qwen3.8-flash-next"]),
        &PriceSettings::default(),
        &PriceTable::embedded(),
        &BTreeSet::new(),
    );
    assert_eq!(rows[0].model, "gateway/qwen3.8-flash-next");
    assert_eq!(rows[0].builtin, "Not in the built-in table, counted as $0");
    assert!(rows[0].unpriced);
}

#[test]
fn a_model_no_log_has_run_shows_the_price_it_was_added_with() {
    let overrides = BTreeMap::from([(
        "openrouter/qwen3.8".to_string(),
        price(0.0, 0.0, 0.0, 0.0, 0.0).into(),
    )]);
    let rows = price_rows(
        &BTreeSet::new(),
        &price_settings(overrides.clone()),
        &PriceTable::embedded(),
        &BTreeSet::new(),
    );
    assert_eq!(rows[0].builtin, "My price: $0 input · $0 output");
    assert!(!rows[0].unpriced);
}

#[test]
fn a_model_added_by_hand_starts_switched_on_at_zero() {
    let row = new_model_row("  openrouter/qwen3.8  ", &[], &PriceTable::embedded()).unwrap();
    assert_eq!(row.model, "openrouter/qwen3.8");
    assert_eq!(row.source, Source::Custom { origin: None });
    assert!(row.unpriced);
    assert_eq!(row.fields, [""; FIELDS]);
    assert_eq!(row.builtin, "Not in the built-in table, counted as $0");
}

#[test]
fn a_model_added_by_hand_that_the_table_knows_starts_at_its_price() {
    let row = new_model_row("claude-opus-5-5", &[], &PriceTable::embedded()).unwrap();
    let known = rows_for(&["claude-opus-5-5"]);
    assert_eq!(row.source, Source::Custom { origin: None });
    assert!(!row.unpriced);
    assert_ne!(row.fields, ["0"; FIELDS]);
    assert_eq!(row.fields, known[0].fields);
    assert_eq!(row.builtin, known[0].builtin);
}

#[test]
fn an_empty_model_id_is_refused_with_an_example() {
    for text in ["", "   "] {
        assert_eq!(
            new_model_row(text, &[], &PriceTable::embedded()).unwrap_err(),
            "Type a model id, e.g. gateway/qwen3.8-flash-next"
        );
    }
}

#[test]
fn a_model_id_that_is_already_a_row_is_refused() {
    let existing = [row_with("openrouter/x", true, ["0"; FIELDS])];
    assert_eq!(
        new_model_row(" openrouter/x ", &existing, &PriceTable::embedded()).unwrap_err(),
        "openrouter/x is already in the list"
    );
}

#[test]
fn a_model_with_my_price_shows_it_switched_on() {
    let overrides = BTreeMap::from([(
        "my-model".to_string(),
        price(1.0, 2.0, 0.1, 1.25, 2.0).into(),
    )]);
    let rows = price_rows(
        &BTreeSet::new(),
        &price_settings(overrides.clone()),
        &PriceTable::embedded(),
        &BTreeSet::new(),
    );
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].model, "my-model");
    assert_eq!(rows[0].source, Source::Custom { origin: None });
    assert_eq!(rows[0].fields, ["1", "2", "0.1", "1.25", "2"]);
}

#[test]
fn a_model_with_my_price_shows_it_in_the_subtitle_and_leaves_the_unpriced_group() {
    let overrides = BTreeMap::from([(
        "my-hand-model".to_string(),
        price(1.551, 7.5, 0.2, 2.5, 4.0).into(),
    )]);
    let rows = price_rows(
        &seen(&["my-hand-model", "a-unknown"]),
        &price_settings(overrides.clone()),
        &PriceTable::embedded(),
        &BTreeSet::new(),
    );
    let models: Vec<&str> = rows.iter().map(|row| row.model.as_str()).collect();
    assert_eq!(models, ["a-unknown", "my-hand-model"]);
    assert_eq!(rows[0].builtin, "Not in the built-in table, counted as $0");
    assert!(rows[0].unpriced);
    assert_eq!(rows[1].builtin, "My price: $1.551 input · $7.5 output");
    assert!(!rows[1].unpriced);
}

#[test]
fn a_known_model_with_my_price_shows_the_own_price_too() {
    let overrides = BTreeMap::from([(
        "claude-opus-5-5".to_string(),
        price(0.4, 0.8, 0.1, 1.25, 2.0).into(),
    )]);
    let rows = price_rows(
        &seen(&["claude-opus-5-5"]),
        &price_settings(overrides.clone()),
        &PriceTable::embedded(),
        &BTreeSet::new(),
    );
    assert_eq!(rows[0].model, "claude-opus-5-5");
    assert_eq!(rows[0].builtin, "My price: $0.4 input · $0.8 output");
    assert!(!rows[0].unpriced);
}

#[test]
fn unknown_models_come_first_then_the_rest_by_name() {
    let overrides = BTreeMap::from([("zz-own".to_string(), price(1.0, 0.0, 0.0, 0.0, 0.0).into())]);
    let rows = price_rows(
        &seen(&[
            "claude-sonnet-5-5",
            "b-unknown",
            "claude-opus-5-5",
            "a-unknown",
        ]),
        &price_settings(overrides.clone()),
        &PriceTable::embedded(),
        &BTreeSet::new(),
    );
    let models: Vec<&str> = rows.iter().map(|row| row.model.as_str()).collect();
    assert_eq!(
        models,
        [
            "a-unknown",
            "b-unknown",
            "claude-opus-5-5",
            "claude-sonnet-5-5",
            "zz-own"
        ]
    );
}

#[test]
fn a_switched_off_row_that_was_never_saved_changes_nothing() {
    let rows = [row_with("m", false, ["3", "1", "1", "1", "1"])];
    let collected = collect_changes(&rows, &BTreeMap::new(), &PriceTable::embedded());
    assert_eq!(collected.changes, BTreeMap::new());
    assert_eq!(collected.errors, [""]);
}

#[test]
fn a_switched_off_own_price_is_removed() {
    let saved = BTreeMap::from([("m".to_string(), price(3.0, 1.0, 1.0, 1.0, 1.0).into())]);
    let rows = [row_with("m", false, ["3", "1", "1", "1", "1"])];
    let collected = collect_changes(&rows, &saved, &PriceTable::embedded());
    assert_eq!(collected.changes["m"], None);
    assert_eq!(collected.errors, [""]);
}

#[test]
fn a_switched_on_row_counts_empty_output_as_zero_and_empty_cache_as_unset() {
    let rows = [row_with("m", true, ["3", "", "", "", ""])];
    let collected = collect_changes(&rows, &BTreeMap::new(), &PriceTable::embedded());
    assert_eq!(
        collected.changes["m"],
        Some(
            ModelPrice {
                input: 3.0,
                output: 0.0,
                ..Default::default()
            }
            .into()
        )
    );
}

#[test]
fn a_row_accepts_comma_decimals_in_every_field() {
    let rows = [row_with("m", true, ["1,5", "15", "0.15", "1.875", "3"])];
    let collected = collect_changes(&rows, &BTreeMap::new(), &PriceTable::embedded());
    assert_eq!(
        collected.changes["m"],
        Some(price(1.5, 15.0, 0.15, 1.875, 3.0).into())
    );
}

#[test]
fn a_bad_field_in_a_row_never_saved_adds_no_price() {
    let rows = [row_with("m", true, ["", "abc", "", "", ""])];
    let collected = collect_changes(&rows, &BTreeMap::new(), &PriceTable::embedded());
    assert_eq!(collected.changes, BTreeMap::new());
    assert_eq!(
        collected.errors,
        ["Output: not a number; the last valid price stays in use"]
    );
}

#[test]
fn an_untouched_own_row_produces_no_change() {
    let saved = BTreeMap::from([("m".to_string(), price(0.075, 0.3, 0.01875, 0.0, 0.0).into())]);
    let mut row = row_with("m", true, ["0"; FIELDS]);
    row.fields = price_texts(&price(0.075, 0.3, 0.01875, 0.0, 0.0));
    let collected = collect_changes(&[row], &saved, &PriceTable::embedded());
    assert_eq!(collected.changes, BTreeMap::new());
    assert_eq!(collected.errors, [""]);
}

#[test]
fn an_edited_own_row_reports_the_new_price() {
    let saved = BTreeMap::from([("m".to_string(), price(5.0, 25.0, 0.5, 6.25, 10.0).into())]);
    let rows = [row_with("m", true, ["6", "25", "0.5", "6.25", "10"])];
    let collected = collect_changes(&rows, &saved, &PriceTable::embedded());
    assert_eq!(
        collected.changes["m"],
        Some(price(6.0, 25.0, 0.5, 6.25, 10.0).into())
    );
    assert_eq!(collected.errors, [""]);
}

#[test]
fn an_own_row_retyped_to_the_saved_value_produces_no_change() {
    let saved = BTreeMap::from([("m".to_string(), price(5.0, 25.0, 0.5, 6.25, 10.0).into())]);
    let rows = [row_with("m", true, ["$5", "25", "0.5", "6.25", "10"])];
    let collected = collect_changes(&rows, &saved, &PriceTable::embedded());
    assert_eq!(collected.changes, BTreeMap::new());
    assert_eq!(collected.errors, [""]);
}

#[test]
fn a_bad_field_keeps_the_last_saved_price_and_names_the_field() {
    let saved = BTreeMap::from([("b".to_string(), price(7.0, 7.0, 7.0, 7.0, 7.0).into())]);
    let rows = [
        row_with("a", true, ["1", "2", "", "", ""]),
        row_with("b", true, ["", "", "", "", "-1"]),
    ];
    let collected = collect_changes(&rows, &saved, &PriceTable::embedded());
    assert_eq!(collected.changes.keys().collect::<Vec<_>>(), vec!["a"]);
    assert_eq!(
        collected.changes["a"],
        Some(
            ModelPrice {
                input: 1.0,
                output: 2.0,
                ..Default::default()
            }
            .into()
        )
    );
    assert_eq!(
        collected.errors,
        [
            String::new(),
            "Cache write 1h: negative; the last valid price stays in use".to_string()
        ]
    );
}

#[test]
fn editing_a_field_arms_the_pending_autosave_timer() {
    let scratch = Scratch::new("timer-arm");
    let path = scratch.file(OPUS_OWN);
    let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
    panel.rebuild();
    panel.edit(0, 0, "6".to_string());
    assert!(panel.pending.running());
    panel.pending.stop();
}

#[test]
fn a_toggle_disarms_the_pending_autosave_timer() {
    let scratch = Scratch::new("timer-disarm");
    let path = scratch.file(OPUS_OWN);
    let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
    panel.rebuild();
    panel.edit(0, 0, "6".to_string());
    panel.choose_source(0, PriceSource::BuiltIn);
    assert!(!panel.pending.running());
}
