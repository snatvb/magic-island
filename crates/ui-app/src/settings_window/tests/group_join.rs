use super::*;

#[test]
fn the_same_model_tab_alone_saves_nothing_and_shows_the_picker() {
    let scratch = Scratch::new("group-tab");
    let text = "session_filters = []\n";
    let path = scratch.file(text);
    let (panel, _events) = started_island(&path, Some(path.clone()), &["qwen3:32b-q4_k_m"]);
    panel.rebuild();
    let row = row_of(&panel, "qwen3:32b-q4_k_m");
    panel.choose_source(row as i32, PriceSource::SameGroup);
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        text,
        "the tab alone must save nothing"
    );
    let back = Settings::from_toml(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert!(
        back.model_groups.is_empty(),
        "the tab alone must create no group"
    );
    let view = panel.views.row_data(row).expect("the row view");
    assert!(view.joining, "the row must show the picker");
    assert_eq!(view.segment, 3, "the Same model segment must be selected");
    assert_eq!(
        view.join_suggested.to_string(),
        "qwen3-32b",
        "the field must be prefilled with the suggested name"
    );
}

#[test]
fn creating_a_group_with_a_typed_name_folds_the_model_into_it() {
    let scratch = Scratch::new("group-typed");
    let path = scratch.file("session_filters = []\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &["qwen3:32b-q4_k_m"]);
    panel.rebuild();
    let row = row_of(&panel, "qwen3:32b-q4_k_m") as i32;
    panel.row_clicked(row);
    panel.choose_source(row, PriceSource::SameGroup);
    panel.group_created(row, "local-qwen3".to_string());
    let back = Settings::from_toml(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(
        back.model_groups["local-qwen3"],
        vec!["qwen3:32b-q4_k_m".to_string()]
    );
    assert_eq!(
        panel.open.borrow().as_deref(),
        Some("local-qwen3"),
        "the open row must follow into the new group"
    );
}

#[test]
fn creating_an_existing_group_name_joins_it_without_a_second_group() {
    let scratch = Scratch::new("group-existing-name");
    let path = scratch.file("session_filters = []\n[model_groups]\nlocal = [\"a\"]\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &["qwen3:32b-q4_k_m", "a"]);
    panel.rebuild();
    let row = row_of(&panel, "qwen3:32b-q4_k_m") as i32;
    panel.choose_source(row, PriceSource::SameGroup);
    panel.group_created(row, "local".to_string());
    let back = Settings::from_toml(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(back.model_groups.len(), 1, "no second group must appear");
    assert_eq!(
        back.model_groups["local"],
        vec!["a".to_string(), "qwen3:32b-q4_k_m".to_string()]
    );
}

#[test]
fn joining_a_group_by_index_adds_the_model_and_keeps_the_group_price() {
    let scratch = Scratch::new("group-by-index");
    let path = scratch.file(
        "session_filters = []\n[model_groups]\nalpha = [\"a\"]\nbeta = [\"b\"]\n[prices.alpha]\ninput = 9.0\noutput = 9.0\ncache_read = 0.9\ncache_write_5m = 0.9\ncache_write_1h = 0.9\n[prices.\"qwen3:32b-q4_k_m\"]\ninput = 1.5\noutput = 2.5\ncache_read = 0.3\ncache_write_5m = 0.4\ncache_write_1h = 0.5\n",
    );
    let (panel, _events) =
        started_island(&path, Some(path.clone()), &["qwen3:32b-q4_k_m", "a", "b"]);
    panel.rebuild();
    let row = row_of(&panel, "qwen3:32b-q4_k_m");
    panel.choose_source(row as i32, PriceSource::SameGroup);
    let view = panel.views.row_data(row).expect("the row view");
    let option = view
        .join_options
        .iter()
        .position(|label| label.to_string().starts_with("alpha"))
        .expect("the alpha option");
    panel.group_joined(row as i32, option as i32);
    let back = Settings::from_toml(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(
        back.model_groups["alpha"],
        vec!["a".to_string(), "qwen3:32b-q4_k_m".to_string()]
    );
    assert_eq!(
        back.prices.get("alpha"),
        Some(&price(9.0, 9.0, 0.9, 0.9, 0.9).into()),
        "the group price must stay"
    );
    assert!(
        !back.prices.contains_key("qwen3:32b-q4_k_m"),
        "the member's own price must go"
    );
}

#[test]
fn refused_group_names_change_nothing() {
    let scratch = Scratch::new("group-refused");
    let text = "session_filters = []\n[model_groups]\nlocal = [\"a\"]\n";
    for name in ["", "  ", "a/b"] {
        let path = scratch.file(text);
        let (panel, _events) =
            started_island(&path, Some(path.clone()), &["qwen3:32b-q4_k_m", "a"]);
        panel.rebuild();
        let row = row_of(&panel, "qwen3:32b-q4_k_m") as i32;
        panel.choose_source(row, PriceSource::SameGroup);
        panel.group_created(row, name.to_string());
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            text,
            "refused name {name:?} must change nothing"
        );
    }
}

#[test]
fn a_member_that_joins_another_group_leaves_its_old_one() {
    let scratch = Scratch::new("group-leave");
    let path = scratch.file(
        "session_filters = []\n[model_groups]\nold = [\"a\"]\n[prices.a]\ninput = 1.5\noutput = 2.5\n",
    );
    let (panel, _events) = started_island(&path, Some(path.clone()), &["a"]);
    panel.rebuild();
    let row = row_of(&panel, "a") as i32;
    panel.choose_source(row, PriceSource::SameGroup);
    panel.group_created(row, "fresh".to_string());
    let back = Settings::from_toml(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(back.model_groups["fresh"], vec!["a".to_string()]);
    assert!(
        !back.model_groups.contains_key("old"),
        "the emptied old group must go: {:?}",
        back.model_groups
    );
}
