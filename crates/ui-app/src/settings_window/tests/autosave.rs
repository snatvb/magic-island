use super::*;

#[test]
fn reset_after_a_broken_start_still_moves_the_island_and_says_it_was_not_saved() {
    let scratch = Scratch::new("reset-broken");
    let path = scratch.file("session_filters = 5\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
    let dragged = Position {
        monitor: None,
        placement: Placement::Free { x: -3000, y: 9000 },
    };
    panel.settings.borrow_mut().position = dragged;
    panel.reset_position();
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "session_filters = 5\n"
    );
    assert_eq!(
        panel.settings.borrow().position,
        Position::default(),
        "Reset refused to move the island because the file it cannot write is broken"
    );
    let status = panel.status.borrow();
    assert!(
        !status.1,
        "the save still failed and must be reported: {}",
        status.0
    );
    assert!(
        status
            .0
            .starts_with("The island is back at the top center; not saved: "),
        "{}",
        status.0
    );
}

#[test]
fn an_autosave_on_a_file_broken_while_running_keeps_the_file_and_the_prices() {
    let scratch = Scratch::new("broken-later");
    let path = scratch.file(OPUS_OWN);
    let (panel, events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
    let half = "session_filters = []\n[prices.other\n";
    std::fs::write(&path, half).unwrap();
    panel.rebuild();
    type_into(&panel, "claude-opus-5", 0, "6");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), half);
    assert!(
        events.try_recv().is_err(),
        "the island got prices that were not saved"
    );
    assert_eq!(
        custom_price(&panel.settings.borrow().prices["claude-opus-5"]).input,
        5.0
    );
}

#[test]
fn an_autosave_on_a_read_only_file_keeps_the_file_and_the_prices() {
    let scratch = Scratch::new("read-only");
    let path = scratch.file(OPUS_OWN);
    let writable = std::fs::metadata(&path).unwrap().permissions();
    let (panel, events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
    let mut read_only = std::fs::metadata(&path).unwrap().permissions();
    read_only.set_readonly(true);
    std::fs::set_permissions(&path, read_only).unwrap();
    panel.rebuild();
    type_into(&panel, "claude-opus-5", 0, "6");
    std::fs::set_permissions(&path, writable).unwrap();
    let after = std::fs::read_to_string(&path).unwrap();
    assert_eq!(after, OPUS_OWN);
    assert!(events.try_recv().is_err());
    let leftovers: Vec<_> = std::fs::read_dir(&scratch.dir)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[test]
fn a_drag_save_and_a_hand_edit_and_an_autosave_keep_all_three() {
    let scratch = Scratch::new("three-writers");
    let path = scratch.file(OPUS_OWN);
    let (panel, events) = started_island(
        &path,
        Some(path.clone()),
        &["claude-opus-5", "claude-sonnet-5-5"],
    );
    panel.rebuild();
    type_into(&panel, "claude-opus-5", 1, "30");
    let moved = Position {
        monitor: Some("\\\\.\\DISPLAY2".to_string()),
        placement: Placement::Free { x: 5, y: 6 },
    };
    magic_island_store::save_position(&path, &moved).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, format!("session_filters = [\"-mine-\"]\n{text}")).unwrap();
    switch_on(&panel, "claude-sonnet-5-5");
    let back = Settings::from_toml(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(back.position, moved);
    assert_eq!(back.session_filters, vec!["-mine-".to_string()]);
    assert_eq!(custom_price(&back.prices["claude-opus-5"]).output, 30.0);
    assert!(back.prices.contains_key("claude-sonnet-5-5"));
    let sent: Vec<DataEvent> = events.try_iter().collect();
    assert_eq!(sent.len(), 2, "{sent:?}");
}

#[test]
fn a_file_fixed_by_hand_after_a_broken_start_takes_prices_again() {
    let scratch = Scratch::new("fixed-later");
    let path = scratch.file("session_filters = 5\n");
    let loaded = magic_island_store::load_settings(Some(&path));
    std::fs::write(&path, OPUS_OWN).unwrap();
    let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
    *panel.settings.borrow_mut() = loaded.settings;
    panel.rebuild();
    switch_on(&panel, "claude-opus-5");
    type_into(&panel, "claude-opus-5", 0, "9");
    assert_eq!(
        prices_on_disk(&path)["claude-opus-5"]
            .as_custom()
            .unwrap()
            .input,
        9.0,
        "the file was fixed by hand, the price is still not saved"
    );
}

#[test]
fn a_rebuild_after_a_hand_edit_sends_the_file_prices_once() {
    let scratch = Scratch::new("rebuild-events");
    let path = scratch.file(OPUS_OWN);
    let (panel, events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
    panel.rebuild();
    assert_eq!(events.try_iter().count(), 0);
    let edited = std::fs::read_to_string(&path)
        .unwrap()
        .replace("input = 5.0", "input = 7.0");
    std::fs::write(&path, edited).unwrap();
    panel.rebuild();
    let sent: Vec<DataEvent> = events.try_iter().collect();
    assert_eq!(sent.len(), 1, "{sent:?}");
    let DataEvent::Prices(settings) = &sent[0] else {
        panic!("expected a prices event, got {:?}", sent[0]);
    };
    assert_eq!(custom_price(&settings.prices["claude-opus-5"]).input, 7.0);
    assert_eq!(
        custom_price(&panel.settings.borrow().prices["claude-opus-5"]).input,
        7.0
    );
    panel.rebuild();
    assert_eq!(events.try_iter().count(), 0);
}

#[test]
fn a_toggle_saves_immediately() {
    let scratch = Scratch::new("toggle-saves");
    let path = scratch.file("session_filters = []\n");
    let (panel, events) = started_island(&path, Some(path.clone()), &["claude-sonnet-5-5"]);
    panel.rebuild();
    panel.choose_source(0, PriceSource::Custom);
    let on_disk = prices_on_disk(&path);
    assert!(on_disk.contains_key("claude-sonnet-5-5"));
    assert!(
        panel
            .settings
            .borrow()
            .prices
            .contains_key("claude-sonnet-5-5")
    );
    assert_eq!(events.try_iter().count(), 1);
}

#[test]
fn a_model_added_by_hand_is_saved_when_a_price_is_typed_and_stays_after_the_window_reopens() {
    let scratch = Scratch::new("added-by-hand");
    let path = scratch.file("session_filters = []\n");
    let (panel, events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
    panel.rebuild();
    panel.add_model("openrouter/x");
    assert_eq!(panel.status.borrow().0, "Type the price for openrouter/x");
    assert!(panel.status.borrow().1);
    assert!(
        !prices_on_disk(&path).contains_key("openrouter/x"),
        "{}",
        std::fs::read_to_string(&path).unwrap()
    );
    type_into(&panel, "openrouter/x", 0, "0.075");
    assert_eq!(panel.status.borrow().0, "✓ Saved");
    assert_eq!(
        prices_on_disk(&path)["openrouter/x"]
            .as_custom()
            .unwrap()
            .input,
        0.075
    );
    let sent: Vec<DataEvent> = events.try_iter().collect();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(matches!(sent[0], DataEvent::Prices(_)));
    panel.rebuild();
    let added = panel
        .rows
        .borrow()
        .iter()
        .find(|row| row.model == "openrouter/x")
        .expect("the model added by hand is gone when the window reopens")
        .clone();
    assert!(
        matches!(added.source, Source::Custom { .. }),
        "My price is off after the window reopened"
    );
}

#[test]
fn the_list_puts_the_snapshot_unpriced_model_first_and_calls_the_rest_agent_priced() {
    let scratch = Scratch::new("snapshot-unpriced");
    let path = scratch.file("session_filters = []\n");
    let loaded = magic_island_store::load_settings(Some(&path));
    let (events, _received) = mpsc::channel();
    let mut snapshot = snapshot_with(&[
        "claude-opus-5-5",
        "gateway/qwen3.8-flash-next",
        "gateway/priced-by-agent",
    ]);
    snapshot.unpriced_models = seen(&["gateway/qwen3.8-flash-next"]);
    snapshot.reported_models = seen(&["gateway/priced-by-agent"]);
    let panel = panel_on_island(
        IslandParts {
            island: slint::Weak::default(),
            placed: Rc::new(Cell::new(None)),
            switches: bridge::DisplaySwitches::new(SpeedWindowSwitches::from_settings(&Settings {
                share_rings: ShareRings::Money,
                share_period: SharePeriod::Week,
                limit_ring: LimitRingMode::Both,
                outer_ring: OuterRing::FiveHour,
                time_mark: TimeMark::On,
                ..Settings::default()
            })),
            clock: fixed_clock(),
            odometers: Rc::new(bridge::IslandOdometers::default()),
        },
        Rc::new(RefCell::new(loaded.settings)),
        Some(path),
        events,
        Arc::new(Mutex::new(Some(snapshot))),
    );
    panel.rebuild();
    let rows = panel.rows.borrow();
    assert_eq!(
        rows.iter()
            .map(|row| row.model.as_str())
            .collect::<Vec<_>>(),
        [
            "gateway/qwen3.8-flash-next",
            "claude-opus-5-5",
            "gateway/priced-by-agent"
        ]
    );
    assert_eq!(rows[0].builtin, "Not in the built-in table, counted as $0");
    assert!(rows[0].unpriced);
    assert_eq!(rows[2].builtin, "Priced by the agent that ran it");
    assert!(!rows[2].unpriced);
}

#[test]
fn adding_a_model_that_is_already_listed_writes_nothing_and_says_so() {
    let scratch = Scratch::new("added-twice");
    let path = scratch.file("session_filters = []\n");
    let (panel, events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
    panel.rebuild();
    panel.add_model("openrouter/x");
    let before = std::fs::read_to_string(&path).unwrap();
    panel.add_model("openrouter/x");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    let status = panel.status.borrow();
    assert_eq!(status.0, "openrouter/x is already in the list");
    assert!(!status.1);
    assert_eq!(
        panel
            .rows
            .borrow()
            .iter()
            .filter(|row| row.model == "openrouter/x")
            .count(),
        1
    );
    assert_eq!(events.try_iter().count(), 0);
}

#[test]
fn an_autosave_of_one_row_leaves_other_rows_tags_alone() {
    let scratch = Scratch::new("relabel-flip");
    let path = scratch.file(OPUS_OWN);
    let (panel, _events) = started_island(
        &path,
        Some(path.clone()),
        &["claude-opus-5", "gateway/old-unknown"],
    );
    panel.rebuild();
    let before = panel
        .views
        .row_data(row_of(&panel, "gateway/old-unknown"))
        .unwrap();
    type_into(&panel, "claude-opus-5", 0, "6");
    let after = panel
        .views
        .row_data(row_of(&panel, "gateway/old-unknown"))
        .unwrap();
    assert_eq!(
        (before.tag.to_string(), before.input_price.to_string()),
        (after.tag.to_string(), after.input_price.to_string()),
        "an autosave of another row flipped this row's tag or numbers"
    );
    assert_eq!(after.tag.to_string(), "no price");
}

#[test]
fn a_rebuild_after_a_hand_edit_of_model_groups_alone_sends_the_file_groups_once() {
    let scratch = Scratch::new("rebuild-groups");
    let path = scratch.file(OPUS_OWN);
    let (panel, events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
    panel.rebuild();
    assert_eq!(events.try_iter().count(), 0);
    let edited = format!("{OPUS_OWN}[model_groups]\nlocal = [\"claude-opus-5\"]\n");
    std::fs::write(&path, edited).unwrap();
    panel.rebuild();
    let sent: Vec<DataEvent> = events.try_iter().collect();
    assert_eq!(sent.len(), 1, "{sent:?}");
    let DataEvent::Prices(settings) = &sent[0] else {
        panic!("expected a prices event, got {:?}", sent[0]);
    };
    assert_eq!(settings.groups["local"], vec!["claude-opus-5".to_string()]);
    assert_eq!(
        panel.settings.borrow().model_groups["local"],
        vec!["claude-opus-5".to_string()]
    );
    panel.rebuild();
    assert_eq!(events.try_iter().count(), 0);
}

#[test]
fn a_rebuild_on_a_file_broken_by_hand_says_prices_are_not_saved() {
    let scratch = Scratch::new("rebuild-broken-status");
    let path = scratch.file(OPUS_OWN);
    let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
    std::fs::write(&path, "session_filters = []\n[prices.other\n").unwrap();
    panel.rebuild();
    let status = panel.status.borrow();
    assert_eq!(
        status.0,
        "settings.toml has an error, prices are not saved until it is fixed"
    );
    assert!(!status.1);
}
