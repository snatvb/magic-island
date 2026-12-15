use super::*;

#[test]
fn critic_renaming_a_group_moves_its_price_key() {
    let scratch = Scratch::new("critic-rename");
    let path = scratch.file("[prices.\"local\"]\ninput = 3.0\n\n[model_groups]\nlocal = [\"a\"]\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &["a"]);
    panel.rebuild();
    let group = row_of(&panel, "local") as i32;
    panel.row_clicked(group);
    panel.name_edited(group, "renamed".to_string());
    assert_eq!(
        panel.open.borrow().as_deref(),
        Some("renamed"),
        "the open row must follow the new name"
    );
    let back = Settings::from_toml(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert!(
        back.prices.contains_key("renamed"),
        "the price key must follow the group name: {:?}",
        back.prices
    );
    assert!(!back.prices.contains_key("local"));
    assert_eq!(back.model_groups["renamed"], vec!["a".to_string()]);
    assert!(!back.model_groups.contains_key("local"));
}

#[test]
fn critic_removing_a_group_drops_its_price_key_unless_the_name_is_a_model() {
    let scratch = Scratch::new("critic-remove");
    let path = scratch.file(
        "[prices.\"local\"]\ninput = 3.0\n\n[prices.\"claude-opus-5-5\"]\ninput = 4.0\n\n[model_groups]\nlocal = [\"a\"]\n\"claude-opus-5-5\" = [\"b\"]\n",
    );
    let (panel, _events) = started_island(&path, Some(path.clone()), &["a", "b"]);
    panel.rebuild();
    panel.remove_group("local");
    panel.remove_group("claude-opus-5-5");
    let back = Settings::from_toml(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert!(
        !back.prices.contains_key("local"),
        "a plain group name loses its key"
    );
    assert!(
        back.prices.contains_key("claude-opus-5-5"),
        "a group named like a model keeps its key: {:?}",
        back.prices
    );
    assert!(back.model_groups.is_empty());
}

#[test]
fn critic_chosen_group_on_a_group_row_moves_its_members() {
    let scratch = Scratch::new("critic-group-chosen");
    let path = scratch.file("[model_groups]\nx = [\"a\"]\ny = [\"b\"]\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &["a", "b"]);
    panel.rebuild();
    panel.group_chosen(row_of(&panel, "x") as i32, 0);
    let back = Settings::from_toml(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert!(
        !back.model_groups.contains_key("x"),
        "{:?}",
        back.model_groups
    );
    assert!(
        back.model_groups["y"].contains(&"a".to_string()),
        "{:?}",
        back.model_groups
    );
    let mut resolving = PriceTable::embedded();
    resolving.set_price_settings(PriceSettings {
        groups: back.model_groups.clone(),
        ..Default::default()
    });
    assert_eq!(
        resolving.group_of("a"),
        Some("y"),
        "choosing another group on a group row must move its members"
    );
}

#[test]
fn critic_a_group_with_its_own_price_has_exactly_one_row() {
    let rows = price_rows(
        &seen(&["a"]),
        &PriceSettings {
            prices: BTreeMap::from([(
                "local".to_string(),
                PriceOverride::Custom {
                    price: price(3.0, 0.0, 0.0, 0.0, 0.0),
                    based_on: None,
                },
            )]),
            groups: BTreeMap::from([("local".to_string(), vec!["a".to_string()])]),
        },
        &PriceTable::embedded(),
        &BTreeSet::new(),
    );
    let locals: Vec<&Source> = rows
        .iter()
        .filter(|row| row.model == "local")
        .map(|row| &row.source)
        .collect();
    assert_eq!(
        locals.len(),
        1,
        "a priced group name must not also build a custom row: {rows:?}"
    );
    assert!(matches!(locals[0], Source::Grouped));
}

#[test]
fn critic_rename_from_the_group_row_index_works_but_leaves_the_duplicate() {
    let scratch = Scratch::new("critic-rename2");
    let path = scratch.file("[prices.\"local\"]\ninput = 3.0\n\n[model_groups]\nlocal = [\"a\"]\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &["a"]);
    panel.rebuild();
    let grouped_index = panel
        .rows
        .borrow()
        .iter()
        .position(|row| row.model == "local" && matches!(row.source, Source::Grouped))
        .expect("a grouped row");
    panel.name_edited(grouped_index as i32, "renamed".to_string());
    let back = Settings::from_toml(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert!(back.prices.contains_key("renamed"), "{:?}", back.prices);
    assert!(!back.prices.contains_key("local"));
    let rows = price_rows(
        &seen(&["a"]),
        &PriceSettings {
            prices: back.prices.clone(),
            groups: back.model_groups.clone(),
        },
        &PriceTable::embedded(),
        &BTreeSet::new(),
    );
    let renamed_rows: Vec<&Source> = rows
        .iter()
        .filter(|row| row.model == "renamed")
        .map(|row| &row.source)
        .collect();
    assert_eq!(
        renamed_rows.len(),
        1,
        "after a rename the group must still have one row: {renamed_rows:?}"
    );
}
