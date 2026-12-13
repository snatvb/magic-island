use super::*;

#[test]
fn a_price_added_by_hand_survives_an_autosave_of_another_model() {
    let scratch = Scratch::new("hand-added");
    let path = scratch.file(OPUS_OWN);
    let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
    let mut text = std::fs::read_to_string(&path).unwrap();
    text.push_str("[prices.\"my-local-model\"]\ninput = 1.0\noutput = 2.0\n");
    std::fs::write(&path, &text).unwrap();
    panel.rebuild();
    type_into(&panel, "claude-opus-5", 0, "6");
    let on_disk = prices_on_disk(&path);
    assert_eq!(on_disk["claude-opus-5"].as_custom().unwrap().input, 6.0);
    assert!(
        on_disk.contains_key("my-local-model"),
        "the hand-added price is gone after an autosave: {}",
        std::fs::read_to_string(&path).unwrap()
    );
}

#[test]
fn a_hand_changed_value_in_another_row_survives_a_switch() {
    let scratch = Scratch::new("hand-changed");
    let path = scratch.file(OPUS_OWN);
    let (panel, _events) = started_island(
        &path,
        Some(path.clone()),
        &["claude-opus-5", "claude-sonnet-5-5"],
    );
    let edited = std::fs::read_to_string(&path)
        .unwrap()
        .replace("input = 5.0", "input = 7.0");
    std::fs::write(&path, edited).unwrap();
    panel.rebuild();
    switch_on(&panel, "claude-sonnet-5-5");
    let on_disk = prices_on_disk(&path);
    assert!(on_disk.contains_key("claude-sonnet-5-5"));
    assert_eq!(
        on_disk["claude-opus-5"].as_custom().unwrap().input,
        7.0,
        "the hand edit of opus was reverted by a switch on another row"
    );
}

#[test]
fn an_untouched_price_is_never_rounded_by_an_autosave() {
    let scratch = Scratch::new("rounding");
    let path = scratch
        .file("[prices.\"gemini-cheap\"]\ninput = 0.075\noutput = 0.3\ncache_read = 0.01875\n");
    let (panel, _events) = started_island(
        &path,
        Some(path.clone()),
        &["gemini-cheap", "claude-opus-5"],
    );
    panel.rebuild();
    switch_on(&panel, "claude-opus-5");
    let on_disk = prices_on_disk(&path);
    assert!(on_disk.contains_key("claude-opus-5"));
    assert_eq!(
        on_disk["gemini-cheap"].as_custom().unwrap().cache_read,
        Some(0.01875),
        "an untouched row was rewritten from its 4-decimal text"
    );
}

#[test]
fn a_hand_written_synthetic_price_survives_an_autosave() {
    let scratch = Scratch::new("synthetic");
    let path = scratch.file("[prices.\"<synthetic>\"]\ninput = 1.0\n");
    let (panel, _events) =
        started_island(&path, Some(path.clone()), &["<synthetic>", "claude-opus-5"]);
    panel.rebuild();
    switch_on(&panel, "claude-opus-5");
    assert!(
        prices_on_disk(&path).contains_key("<synthetic>"),
        "{}",
        std::fs::read_to_string(&path).unwrap()
    );
}

#[test]
fn a_hand_edit_made_while_the_window_is_open_survives_two_autosaves() {
    let scratch = Scratch::new("open-hand-edit");
    let path = scratch.file(&format!("{OPUS_OWN}{SONNET_OWN}"));
    let (panel, _events) = started_island(
        &path,
        Some(path.clone()),
        &["claude-opus-5", "claude-sonnet-5-5"],
    );
    panel.rebuild();
    hand_edit(&path, "input = 5.0", "input = 7.0");
    type_into(&panel, "claude-sonnet-5-5", 0, "1.5");
    assert_eq!(
        prices_on_disk(&path)["claude-opus-5"]
            .as_custom()
            .unwrap()
            .input,
        7.0
    );
    type_into(&panel, "claude-sonnet-5-5", 0, "1.75");
    assert_eq!(
        prices_on_disk(&path)["claude-sonnet-5-5"]
            .as_custom()
            .unwrap()
            .input,
        1.75
    );
    assert_eq!(
        prices_on_disk(&path)["claude-opus-5"]
            .as_custom()
            .unwrap()
            .input,
        7.0,
        "the opus row was never touched in the window; its hand edit was reverted by the second autosave"
    );
}

#[test]
fn a_hand_edit_of_a_model_just_saved_in_the_window_survives_the_next_autosave() {
    let scratch = Scratch::new("saved-then-hand-edit");
    let path = scratch.file(&format!("{OPUS_OWN}{SONNET_OWN}"));
    let (panel, _events) = started_island(
        &path,
        Some(path.clone()),
        &["claude-opus-5", "claude-sonnet-5-5"],
    );
    panel.rebuild();
    type_into(&panel, "claude-opus-5", 0, "6");
    hand_edit(&path, "input = 6.0", "input = 8.0");
    type_into(&panel, "claude-sonnet-5-5", 0, "1.5");
    assert_eq!(
        prices_on_disk(&path)["claude-opus-5"]
            .as_custom()
            .unwrap()
            .input,
        8.0,
        "the window wrote its own earlier opus price over the hand edit"
    );
}

#[test]
fn a_price_added_by_hand_after_the_window_switched_it_off_survives_the_next_autosave() {
    let scratch = Scratch::new("off-then-hand-add");
    let path = scratch.file(&format!("{OPUS_OWN}{SONNET_OWN}"));
    let (panel, _events) = started_island(
        &path,
        Some(path.clone()),
        &["claude-opus-5", "claude-sonnet-5-5"],
    );
    panel.rebuild();
    let opus = row_of(&panel, "claude-opus-5");
    panel.rows.borrow_mut()[opus].source = Source::BuiltIn;
    panel.autosave();
    assert!(!prices_on_disk(&path).contains_key("claude-opus-5"));
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, format!("{text}{OPUS_OWN}")).unwrap();
    type_into(&panel, "claude-sonnet-5-5", 0, "1.5");
    assert!(
        prices_on_disk(&path).contains_key("claude-opus-5"),
        "the window removed the opus price again although it was added by hand after the switch-off"
    );
}

#[test]
fn a_hand_added_price_for_a_listed_model_survives_two_autosaves_while_open() {
    let scratch = Scratch::new("open-hand-add");
    let path = scratch.file(OPUS_OWN);
    let (panel, _events) = started_island(
        &path,
        Some(path.clone()),
        &["claude-opus-5", "claude-sonnet-5-5"],
    );
    panel.rebuild();
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, format!("{text}{SONNET_OWN}")).unwrap();
    type_into(&panel, "claude-opus-5", 0, "6");
    assert!(prices_on_disk(&path).contains_key("claude-sonnet-5-5"));
    type_into(&panel, "claude-opus-5", 0, "6.5");
    assert!(
        prices_on_disk(&path).contains_key("claude-sonnet-5-5"),
        "the sonnet row was never touched in the window; its hand-added price was removed: {}",
        std::fs::read_to_string(&path).unwrap()
    );
}

#[test]
fn a_price_removed_by_hand_while_the_window_is_open_stays_removed() {
    let scratch = Scratch::new("open-hand-remove");
    let path = scratch.file(&format!("{OPUS_OWN}{SONNET_OWN}"));
    let (panel, _events) = started_island(
        &path,
        Some(path.clone()),
        &["claude-opus-5", "claude-sonnet-5-5"],
    );
    panel.rebuild();
    std::fs::write(&path, SONNET_OWN).unwrap();
    type_into(&panel, "claude-sonnet-5-5", 0, "1.5");
    assert!(!prices_on_disk(&path).contains_key("claude-opus-5"));
    type_into(&panel, "claude-sonnet-5-5", 0, "1.75");
    assert!(
        !prices_on_disk(&path).contains_key("claude-opus-5"),
        "the opus row was never touched in the window; the price removed by hand came back"
    );
}

#[test]
fn an_untouched_field_of_an_edited_row_keeps_its_fifth_decimal() {
    let scratch = Scratch::new("field-rounding");
    let path = scratch
        .file("[prices.\"gemini-cheap\"]\ninput = 0.075\noutput = 0.3\ncache_read = 0.01875\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &["gemini-cheap"]);
    panel.rebuild();
    type_into(&panel, "gemini-cheap", 0, "0.08");
    let on_disk = prices_on_disk(&path);
    assert_eq!(on_disk["gemini-cheap"].as_custom().unwrap().input, 0.08);
    assert_eq!(
        on_disk["gemini-cheap"].as_custom().unwrap().cache_read,
        Some(0.01875),
        "only Input was edited; Cache read was rewritten from its 4-decimal text"
    );
}

#[test]
fn merged_price_keeps_an_unchanged_field_at_the_exact_base_value() {
    let base = price(0.075, 0.3, 0.01875, 0.06, 0.12);
    let fields = price_texts(&base);
    assert_ne!(fields[2], "0.01875", "the displayed text is rounded");
    let merged = merged_price(&fields, Some(&base)).unwrap();
    assert_eq!(merged.cache_read, Some(0.01875));
    assert_eq!(merged, base);
}

#[test]
fn merged_price_parses_a_changed_field() {
    let base = price(5.0, 25.0, 0.5, 6.25, 10.0);
    let fields = ["6", "25", "0.5", "6.25", "10"].map(str::to_string);
    assert_eq!(
        merged_price(&fields, Some(&base)).unwrap(),
        price(6.0, 25.0, 0.5, 6.25, 10.0)
    );
}

#[test]
fn merged_price_names_the_field_of_a_bad_change() {
    let base = price(5.0, 25.0, 0.5, 6.25, 10.0);
    let fields = ["5", "abc", "0.5", "6.25", "10"].map(str::to_string);
    assert_eq!(
        merged_price(&fields, Some(&base)).unwrap_err(),
        "Output: not a number"
    );
}

#[test]
fn merged_price_without_a_base_parses_every_field() {
    let fields = ["1", "2", "3", "4", "5"].map(str::to_string);
    assert_eq!(
        merged_price(&fields, None).unwrap(),
        price(1.0, 2.0, 3.0, 4.0, 5.0)
    );
    let bad = ["1", "2", "-3", "4", "5"].map(str::to_string);
    assert_eq!(
        merged_price(&bad, None).unwrap_err(),
        "Cache read: negative"
    );
}
