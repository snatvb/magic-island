use super::*;

fn group_settings(members: &[&str]) -> PriceSettings {
    PriceSettings {
        prices: BTreeMap::new(),
        groups: BTreeMap::from([(
            "local".to_string(),
            members.iter().map(|id| id.to_string()).collect(),
        )]),
    }
}

#[test]
fn a_group_row_replaces_its_members_without_their_own_price() {
    let rows = price_rows(
        &seen(&["a", "b", "c"]),
        &group_settings(&["a", "b"]),
        &PriceTable::embedded(),
        &BTreeSet::new(),
    );
    let group = rows
        .iter()
        .find(|row| row.model == "local")
        .expect("a group row");
    assert_eq!(group.members, vec!["a".to_string(), "b".to_string()]);
    assert!(rows.iter().all(|row| row.model != "a" && row.model != "b"));
    assert!(rows.iter().any(|row| row.model == "c"));
}

#[test]
fn a_member_with_its_own_price_keeps_its_row() {
    let mut settings = group_settings(&["a", "b"]);
    settings
        .prices
        .insert("a".to_string(), price(1.0, 2.0, 0.0, 0.0, 0.0).into());
    let rows = price_rows(
        &seen(&["a", "b"]),
        &settings,
        &PriceTable::embedded(),
        &BTreeSet::new(),
    );
    assert!(
        rows.iter().any(|row| row.model == "a"),
        "a priced member lost its row"
    );
    let group = rows.iter().find(|row| row.model == "local").unwrap();
    assert_eq!(group.members, vec!["a".to_string(), "b".to_string()]);
}

fn dropdown_options(view: &PriceRowView) -> Vec<String> {
    view.group_options
        .iter()
        .map(|option| option.to_string())
        .collect()
}

#[test]
fn the_same_model_dropdown_of_a_model_row_lists_groups_and_new_group() {
    let settings = group_settings(&["a", "b"]);
    let table = PriceTable::embedded();
    let rows = price_rows(&seen(&["a", "b", "c"]), &settings, &table, &BTreeSet::new());
    let model_row = rows.iter().find(|row| row.model == "c").unwrap();
    let mut resolving = table.clone();
    resolving.set_price_settings(settings);
    let view = row_view(model_row, "", false, &table, &resolving);
    assert_eq!(dropdown_options(&view), ["local · 2 members", "New group…"]);
    assert_eq!(view.group_selected, usize::MAX as i32);
}

#[test]
fn the_dropdown_of_a_group_row_lists_other_groups_and_candidates() {
    let settings = PriceSettings {
        groups: std::collections::BTreeMap::from([
            ("x".to_string(), vec!["a".to_string()]),
            ("y".to_string(), vec!["b".to_string()]),
        ]),
        ..Default::default()
    };
    let table = PriceTable::embedded();
    let rows = price_rows(&seen(&["a", "b", "c"]), &settings, &table, &BTreeSet::new());
    let group_row = rows.iter().find(|row| row.model == "x").unwrap();
    let mut resolving = table.clone();
    resolving.set_price_settings(settings);
    let view = row_view(group_row, "", false, &table, &resolving);
    assert_eq!(dropdown_options(&view), ["y · 1 member", "b", "c"]);
    assert_eq!(view.group_selected, usize::MAX as i32);
}

#[test]
fn the_group_tag_agrees_with_the_member_count() {
    let table = PriceTable::embedded();
    for members in [vec!["a"], vec!["a", "b", "c"]] {
        let settings = group_settings(&members);
        let rows = price_rows(&seen(&members), &settings, &table, &BTreeSet::new());
        let group = rows.iter().find(|row| row.model == "local").unwrap();
        let mut resolving = table.clone();
        resolving.set_price_settings(settings);
        let view = row_view(group, "", false, &table, &resolving);
        let expected = if members.len() == 1 {
            "group · 1 member"
        } else {
            "group · 3 members"
        };
        assert_eq!(view.tag, expected, "{members:?}");
    }
}

#[test]
fn the_same_model_dropdown_of_a_one_member_group_says_member() {
    let table = PriceTable::embedded();
    let settings = group_settings(&["a"]);
    let rows = price_rows(&seen(&["a", "b"]), &settings, &table, &BTreeSet::new());
    let model_row = rows.iter().find(|row| row.model == "b").unwrap();
    let mut resolving = table.clone();
    resolving.set_price_settings(settings);
    let view = row_view(model_row, "", false, &table, &resolving);
    assert_eq!(dropdown_options(&view), ["local · 1 member", "New group…"]);
}

#[test]
fn a_group_row_without_a_price_is_unpriced_and_removable() {
    let rows = price_rows(
        &seen(&["a"]),
        &group_settings(&["a"]),
        &PriceTable::embedded(),
        &BTreeSet::new(),
    );
    let group = rows.iter().find(|row| row.model == "local").unwrap();
    assert!(group.unpriced);
    assert!(group.removable);
}

#[test]
fn a_group_with_a_reported_member_is_priced_by_the_agent() {
    let rows = price_rows(
        &seen(&["a"]),
        &group_settings(&["a"]),
        &PriceTable::embedded(),
        &seen(&["a"]),
    );
    let group = rows.iter().find(|row| row.model == "local").unwrap();
    assert!(group.priced_by_agent);
    assert!(!group.unpriced);
}

#[test]
fn adding_and_removing_a_member_updates_the_file() {
    let scratch = Scratch::new("group-members");
    let path = scratch.file("session_filters = []\n[model_groups]\nlocal = [\"a\"]\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &["a", "b"]);
    panel.rebuild();
    let index = row_of(&panel, "local");
    panel.member_chosen(index as i32, 0);
    let back = Settings::from_toml(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(
        back.model_groups["local"],
        vec!["a".to_string(), "b".to_string()]
    );
    panel.member_removed(row_of(&panel, "local") as i32, 1);
    let back = Settings::from_toml(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(back.model_groups["local"], vec!["a".to_string()]);
}

#[test]
fn choosing_a_new_group_from_a_model_row_creates_it_with_a_suggested_name() {
    let scratch = Scratch::new("group-new");
    let path = scratch.file("session_filters = []\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &["qwen3:32b-q4_k_m"]);
    panel.rebuild();
    panel.choose_source(
        row_of(&panel, "qwen3:32b-q4_k_m") as i32,
        PriceSource::SameGroup,
    );
    let back = Settings::from_toml(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(
        back.model_groups["qwen3-32b"],
        vec!["qwen3:32b-q4_k_m".to_string()]
    );
}

const BASE_OWN: &str = "[prices.base]\ninput = 1.0\noutput = 2.0\ncache_read = 0.1\ncache_write_5m = 0.2\ncache_write_1h = 0.3\n";

#[test]
fn same_group_moves_a_member_price_under_the_group_name() {
    let scratch = Scratch::new("group-move");
    for (entry, expected) in [
        (
            "same_as = \"base\"\n",
            PriceOverride::Linked {
                model: "base".to_string(),
            },
        ),
        (
            "input = 1.5\noutput = 2.5\ncache_read = 0.3\ncache_write_5m = 0.4\ncache_write_1h = 0.5\n",
            price(1.5, 2.5, 0.3, 0.4, 0.5).into(),
        ),
    ] {
        let path = scratch.file(&format!(
            "session_filters = []\n{BASE_OWN}\n[prices.\"qwen3:32b-q4_k_m\"]\n{entry}\n"
        ));
        let (panel, _events) =
            started_island(&path, Some(path.clone()), &["qwen3:32b-q4_k_m", "base"]);
        panel.rebuild();
        let member = row_of(&panel, "qwen3:32b-q4_k_m") as i32;
        panel.row_clicked(member);
        panel.choose_source(member, PriceSource::SameGroup);
        panel.autosave();
        assert_eq!(
            panel.open.borrow().as_deref(),
            Some("qwen3-32b"),
            "the open row must follow the member into the group: {entry}"
        );
        let rows = panel.rows.borrow();
        assert!(
            rows.iter().all(|row| row.model != "qwen3:32b-q4_k_m"),
            "the member must fold into the group: {entry}"
        );
        assert!(
            rows.iter().any(|row| row.model == "qwen3-32b"),
            "the group row must appear: {entry}"
        );
        drop(rows);
        let back = Settings::from_toml(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            back.prices.get("qwen3-32b"),
            Some(&expected),
            "the price must move under the group name: {entry}"
        );
        assert!(
            !back.prices.contains_key("qwen3:32b-q4_k_m"),
            "the member's old key must go with the move: {entry}"
        );
    }
}

#[test]
fn same_group_moves_a_grouped_member_price_under_the_group_name() {
    let scratch = Scratch::new("group-move-grouped");
    let path = scratch.file(&format!(
        "session_filters = []\n[model_groups]\nlocal = [\"qwen3:32b-q4_k_m\"]\n{BASE_OWN}\n[prices.\"qwen3:32b-q4_k_m\"]\nsame_as = \"base\"\n"
    ));
    let (panel, _events) = started_island(&path, Some(path.clone()), &["qwen3:32b-q4_k_m", "base"]);
    panel.rebuild();
    panel.choose_source(
        row_of(&panel, "qwen3:32b-q4_k_m") as i32,
        PriceSource::SameGroup,
    );
    panel.autosave();
    let rows = panel.rows.borrow();
    assert!(
        rows.iter().all(|row| row.model != "qwen3:32b-q4_k_m"),
        "the grouped member must fold into the group"
    );
    let group = rows
        .iter()
        .find(|row| row.model == "local")
        .expect("the group row must appear");
    assert!(
        group.builtin.starts_with("Same as base"),
        "the group row must be priced by the link, got {:?}",
        group.builtin
    );
    drop(rows);
    let back = Settings::from_toml(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(
        back.prices.get("local"),
        Some(&PriceOverride::Linked {
            model: "base".to_string()
        }),
        "the price must move under the group name"
    );
    assert!(
        !back.prices.contains_key("qwen3:32b-q4_k_m"),
        "the member's old key must go with the move"
    );
}

#[test]
fn a_grouped_row_without_a_price_writes_nothing() {
    let scratch = Scratch::new("group-noprice");
    let path = scratch.file("session_filters = []\n[model_groups]\nlocal = [\"a\"]\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &["a"]);
    panel.rebuild();
    panel.autosave();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(
        !text.contains("[prices"),
        "a priceless group wrote a zero price: {text}"
    );
}

#[test]
fn same_group_keeps_the_price_the_group_already_has() {
    let scratch = Scratch::new("group-keep");
    let group_own =
        "input = 9.0\noutput = 9.0\ncache_read = 0.9\ncache_write_5m = 0.9\ncache_write_1h = 0.9\n";
    let member_own =
        "input = 1.5\noutput = 2.5\ncache_read = 0.3\ncache_write_5m = 0.4\ncache_write_1h = 0.5\n";
    for (case, group, member_line) in [
        (
            "member already listed",
            "local",
            "local = [\"qwen3:32b-q4_k_m\"]",
        ),
        (
            "suggested name taken",
            "qwen3-32b",
            "qwen3-32b = [\"qwen3:32b-q8_0\"]",
        ),
    ] {
        let path = scratch.file(&format!(
            "session_filters = []\n[model_groups]\n{member_line}\n[prices.{group}]\n{group_own}\n[prices.\"qwen3:32b-q4_k_m\"]\n{member_own}\n"
        ));
        let (panel, _events) = started_island(&path, Some(path.clone()), &["qwen3:32b-q4_k_m"]);
        panel.rebuild();
        panel.choose_source(
            row_of(&panel, "qwen3:32b-q4_k_m") as i32,
            PriceSource::SameGroup,
        );
        panel.autosave();
        let back = Settings::from_toml(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            back.prices.get(group),
            Some(&price(9.0, 9.0, 0.9, 0.9, 0.9).into()),
            "the group price must stay: {case}"
        );
        assert!(
            !back.prices.contains_key("qwen3:32b-q4_k_m"),
            "the member's own price must go: {case}"
        );
        assert!(
            back.model_groups[group].contains(&"qwen3:32b-q4_k_m".to_string()),
            "the member must be in the group: {case}"
        );
    }
}

#[test]
fn a_group_without_a_price_saves_a_typed_zero_and_nothing_while_untouched() {
    let scratch = Scratch::new("group-zero");
    let path = scratch.file("session_filters = []\n[model_groups]\nlocal = [\"a\"]\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &["a"]);
    panel.rebuild();
    panel.autosave();
    let back = Settings::from_toml(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert!(
        !back.prices.contains_key("local"),
        "an untouched group must save no price"
    );
    let row = row_of(&panel, "local") as i32;
    panel.edit(row, 0, "0".to_string());
    panel.edit(row, 1, "0".to_string());
    panel.autosave();
    let back = Settings::from_toml(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(
        back.prices.get("local"),
        Some(&PriceOverride::Custom {
            price: ModelPrice {
                input: 0.0,
                output: 0.0,
                cache_read: None,
                cache_write_5m: None,
                cache_write_1h: None,
                long_context: None,
            },
            based_on: None,
        }),
        "a typed zero must be saved"
    );
}

#[test]
fn joining_the_group_its_link_points_at_turns_the_link_into_a_price() {
    let scratch = Scratch::new("group-unlink");
    let own =
        "input = 1.5\noutput = 2.5\ncache_read = 0.3\ncache_write_5m = 0.4\ncache_write_1h = 0.5\n";
    let copied = |based_on: Option<&str>| PriceOverride::Custom {
        price: price(1.5, 2.5, 0.3, 0.4, 0.5),
        based_on: based_on.map(str::to_string),
    };
    type Join = fn(&SettingsPanel);
    let rows: [(&str, &str, Join, PriceOverride); 3] = [
        (
            "add member",
            "local",
            |panel| {
                let row = row_of(panel, "local");
                let index = panel.rows.borrow()[row]
                    .member_options
                    .iter()
                    .position(|model| model == "qwen3:32b-q4_k_m")
                    .unwrap();
                panel.member_chosen(row as i32, index as i32);
            },
            copied(Some("qwen3:32b-q4_k_m")),
        ),
        (
            "choose group",
            "local",
            |panel| {
                panel.group_chosen(row_of(panel, "qwen3:32b-q4_k_m") as i32, 0);
            },
            copied(Some("qwen3:32b-q4_k_m")),
        ),
        (
            "same model",
            "qwen3-32b",
            |panel| {
                panel.choose_source(
                    row_of(panel, "qwen3:32b-q4_k_m") as i32,
                    PriceSource::SameGroup,
                );
            },
            copied(None),
        ),
    ];
    for (case, group, join, expected) in rows {
        let path = scratch.file(&format!(
            "session_filters = []\n[model_groups]\n{group} = [\"claude-opus-5-5\"]\n[prices.{group}]\nsame_as = \"qwen3:32b-q4_k_m\"\n[prices.\"qwen3:32b-q4_k_m\"]\n{own}\n"
        ));
        let (panel, _events) = started_island(
            &path,
            Some(path.clone()),
            &["claude-opus-5-5", "qwen3:32b-q4_k_m"],
        );
        panel.rebuild();
        let options = panel.rows.borrow()[row_of(&panel, group)]
            .based_options
            .clone();
        assert!(
            !options.contains(&"claude-opus-5-5".to_string()),
            "a group must not offer its own member as Same as: {case} {options:?}"
        );
        join(&panel);
        let back = Settings::from_toml(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert!(
            back.model_groups[group].contains(&"qwen3:32b-q4_k_m".to_string()),
            "the model must join the group: {case}"
        );
        assert_eq!(
            back.prices.get(group),
            Some(&expected),
            "the link must become the price it pointed at: {case}"
        );
    }
}
