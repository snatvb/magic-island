use super::*;

#[test]
fn a_linked_row_shows_its_targets_price_and_the_linked_chip() {
    let scratch = Scratch::new("link-show");
    let path = scratch.file("[prices.\"m\"]\nsame_as = \"claude-opus-5-5\"\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &["m"]);
    panel.rebuild();
    let index = row_of(&panel, "m");
    let row = panel.rows.borrow()[index].clone();
    assert!(row.linked);
    assert_eq!(row.based_on.as_deref(), Some("claude-opus-5-5"));
    assert_eq!(row.fields, ["4", "20", "0.2", "5", "8"]);
    assert_eq!(
        row.builtin,
        "Same as claude-opus-5-5: $4 input · $20 output"
    );
    let view = panel.views.row_data(index).unwrap();
    assert_eq!(view.chip.to_string(), "linked");
    assert!(!view.relink);
}

#[test]
fn a_linked_row_to_a_tiered_model_shows_the_tier_note() {
    let scratch = Scratch::new("link-tier");
    let path = scratch.file("[prices.\"m\"]\nsame_as = \"claude-haiku-5-5\"\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &["m"]);
    panel.rebuild();
    let index = row_of(&panel, "m");
    let row = panel.rows.borrow()[index].clone();
    assert_eq!(
        row.builtin,
        "Same as claude-haiku-5-5: $0.1 input · $0.5 output · long context above 100k"
    );
    assert!(row.long_context);
    assert_eq!(row.tier_threshold, "100000");
}

#[test]
fn a_linked_row_to_a_free_model_says_free() {
    let scratch = Scratch::new("link-free");
    let path = scratch.file("[prices.\"m\"]\nsame_as = \"<synthetic>\"\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &["m"]);
    panel.rebuild();
    let index = row_of(&panel, "m");
    let row = panel.rows.borrow()[index].clone();
    assert_eq!(row.builtin, "Same as <synthetic>: Free");
    assert!(row.linked);
}

#[test]
fn a_linked_row_to_a_model_with_no_price_says_so() {
    let scratch = Scratch::new("link-broken");
    let path = scratch.file("[prices.\"m\"]\nsame_as = \"gone-model\"\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &["m"]);
    panel.rebuild();
    let index = row_of(&panel, "m");
    let row = panel.rows.borrow()[index].clone();
    assert_eq!(
        row.builtin,
        "Same as gone-model: no price found, counted as $0"
    );
    assert!(row.linked);
    let view = panel.views.row_data(index).unwrap();
    assert_eq!(view.chip.to_string(), "linked");
}

#[test]
fn editing_a_linked_row_breaks_the_link_into_a_copy() {
    let scratch = Scratch::new("link-break");
    let path = scratch.file("[prices.\"m\"]\nsame_as = \"claude-opus-5-5\"\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &["m"]);
    panel.rebuild();
    let index = row_of(&panel, "m");
    panel.edit(index as i32, 0, "5".to_string());
    panel.pending.stop();
    panel.autosave();
    let row = panel.rows.borrow()[index].clone();
    assert!(!row.linked);
    assert_eq!(row.based_on.as_deref(), Some("claude-opus-5-5"));
    assert_eq!(row.fields[0], "5");
    let view = panel.views.row_data(index).unwrap();
    assert_eq!(view.chip.to_string(), "copy · edited");
    assert!(view.relink);
    assert_eq!(
        prices_on_disk(&path)["m"],
        PriceOverride::Custom {
            price: price(5.0, 20.0, 0.2, 5.0, 8.0),
            based_on: Some("claude-opus-5-5".to_string()),
        }
    );
}

#[test]
fn relink_makes_a_broken_copy_linked_again_and_drops_the_edits() {
    let scratch = Scratch::new("link-relink");
    let path = scratch.file("[prices.\"m\"]\nsame_as = \"claude-opus-5-5\"\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &["m"]);
    panel.rebuild();
    let index = row_of(&panel, "m");
    panel.edit(index as i32, 0, "5".to_string());
    panel.pending.stop();
    panel.autosave();
    panel.relink(index as i32);
    let row = panel.rows.borrow()[index].clone();
    assert!(row.linked);
    assert_eq!(row.fields[0], "4");
    assert_eq!(
        prices_on_disk(&path)["m"],
        PriceOverride::Linked {
            model: "claude-opus-5-5".to_string()
        }
    );
    let view = panel.views.row_data(index).unwrap();
    assert_eq!(view.chip.to_string(), "linked");
    assert!(!view.relink);
}

#[test]
fn picking_a_model_on_an_added_row_saves_same_as_immediately() {
    let scratch = Scratch::new("link-pick-added");
    let path = scratch.file("session_filters = []\n");
    let (panel, events) = started_island(&path, Some(path.clone()), &[]);
    panel.rebuild();
    panel.add_model("gateway/team-model");
    let index = row_of(&panel, "gateway/team-model");
    let choice = panel.rows.borrow()[index]
        .based_options
        .iter()
        .position(|option| option == "claude-opus-5-5")
        .expect("opus is offered");
    panel.based_chosen(index as i32, choice as i32);
    let row = panel.rows.borrow()[index].clone();
    assert!(row.linked);
    assert_eq!(row.based_on.as_deref(), Some("claude-opus-5-5"));
    assert_eq!(row.fields[0], "4");
    assert_eq!(
        prices_on_disk(&path)["gateway/team-model"],
        PriceOverride::Linked {
            model: "claude-opus-5-5".to_string()
        }
    );
    assert_eq!(events.try_iter().count(), 1);
    assert_eq!(panel.status.borrow().0, "✓ Saved");
}

#[test]
fn picking_none_keeps_the_current_numbers_as_an_own_price() {
    let scratch = Scratch::new("link-none");
    let path = scratch.file("[prices.\"m\"]\nsame_as = \"claude-opus-5-5\"\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &["m"]);
    panel.rebuild();
    let index = row_of(&panel, "m");
    let choice = panel.rows.borrow()[index]
        .based_options
        .iter()
        .position(|option| option == "None")
        .expect("None is offered");
    panel.based_chosen(index as i32, choice as i32);
    let row = panel.rows.borrow()[index].clone();
    assert!(!row.linked);
    assert_eq!(row.based_on, None);
    assert_eq!(row.fields[0], "4");
    let view = panel.views.row_data(index).unwrap();
    assert_eq!(view.chip.to_string(), "");
    assert!(!view.relink);
    assert_eq!(
        prices_on_disk(&path)["m"],
        PriceOverride::Custom {
            price: price(4.0, 20.0, 0.2, 5.0, 8.0),
            based_on: None,
        }
    );
}

#[test]
fn switching_my_price_off_and_on_while_linked_starts_fresh_without_a_link() {
    let scratch = Scratch::new("link-toggle");
    let path = scratch.file("[prices.\"m\"]\nsame_as = \"claude-opus-5-5\"\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &["m"]);
    panel.rebuild();
    let index = row_of(&panel, "m");
    panel.toggle(index as i32, false);
    assert!(!prices_on_disk(&path).contains_key("m"));
    panel.toggle(index as i32, true);
    let row = panel.rows.borrow()[index].clone();
    assert!(!row.linked);
    assert_eq!(row.based_on, None);
    assert_eq!(row.fields, ["0"; FIELDS]);
    let view = panel.views.row_data(index).unwrap();
    assert_eq!(view.chip.to_string(), "");
}

#[test]
fn the_dropdown_offers_none_then_the_priced_models_without_the_rows_own() {
    let scratch = Scratch::new("link-options");
    let path = scratch.file("[prices.\"m\"]\nsame_as = \"claude-opus-5-5\"\n");
    let (panel, _events) = started_island(
        &path,
        Some(path.clone()),
        &["m", "claude-sonnet-5-5", "qwen3.8-flash-next"],
    );
    panel.rebuild();
    let index = row_of(&panel, "m");
    let options = panel.rows.borrow()[index].based_options.clone();
    assert_eq!(options[0], "None");
    assert!(
        !options.contains(&"m".to_string()),
        "a row's own model is in its dropdown"
    );
    assert!(options.contains(&"claude-opus-5-5".to_string()));
    assert!(options.contains(&"claude-sonnet-5-5".to_string()));
    assert!(
        !options.contains(&"qwen3.8-flash-next".to_string()),
        "an unpriced row is offered"
    );
    let rest = &options[1..];
    let mut sorted = rest.to_vec();
    sorted.sort();
    assert_eq!(rest, sorted.as_slice(), "options are not sorted by id");
}

#[test]
fn a_selected_target_that_is_not_offered_is_appended_to_the_dropdown() {
    let scratch = Scratch::new("link-append");
    let path = scratch.file("[prices.\"m\"]\nbased_on = \"gone-model\"\ninput = 1.0\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &["m"]);
    panel.rebuild();
    let index = row_of(&panel, "m");
    let options = panel.rows.borrow()[index].based_options.clone();
    assert_eq!(options.last().map(String::as_str), Some("gone-model"));
    let view = panel.views.row_data(index).unwrap();
    assert_eq!(view.based_selected, (options.len() - 1) as i32);
}

#[test]
fn changing_a_linked_models_price_refreshes_the_linked_row() {
    let scratch = Scratch::new("link-refresh");
    let path = scratch.file(
        "[prices.\"m\"]\nsame_as = \"x\"\n[prices.\"x\"]\ninput = 1.0\noutput = 2.0\ncache_read = 0.0\ncache_write_5m = 0.0\ncache_write_1h = 0.0\n",
    );
    let (panel, _events) = started_island(&path, Some(path.clone()), &["m", "x"]);
    panel.rebuild();
    let m = row_of(&panel, "m");
    assert_eq!(panel.rows.borrow()[m].fields[0], "1");
    let x = row_of(&panel, "x");
    panel.edit(x as i32, 0, "9".to_string());
    panel.pending.stop();
    panel.autosave();
    assert_eq!(panel.rows.borrow()[m].fields[0], "9");
    assert_eq!(
        panel.rows.borrow()[m].builtin,
        "Same as x: $9 input · $2 output"
    );
}
