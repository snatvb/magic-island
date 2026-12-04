use super::*;

#[test]
fn only_a_model_the_logs_never_saw_can_be_removed() {
    let overrides = BTreeMap::from([
        ("mine".to_string(), price(1.0, 2.0, 0.0, 0.0, 0.0)),
        ("seen-mine".to_string(), price(2.0, 3.0, 0.0, 0.0, 0.0)),
    ]);
    let rows = price_rows(
        &seen(&["seen-mine", "seen-plain"]),
        &overrides,
        &PriceTable::embedded(),
        &BTreeSet::new(),
        &BTreeSet::new(),
    );
    let removable = |model: &str| {
        rows.iter()
            .find(|row| row.model == model)
            .unwrap_or_else(|| panic!("{model} has no row"))
            .removable
    };
    assert!(removable("mine"));
    assert!(!removable("seen-mine"), "a seen model has its own price");
    assert!(!removable("seen-plain"));
    let added = new_model_row("hand/x", &[], &PriceTable::embedded()).unwrap();
    assert!(added.removable);
}

#[test]
fn removing_a_price_the_logs_never_saw_deletes_it_from_the_file() {
    let hand = "[prices.\"my-hand-model\"]\ninput = 1.5\noutput = 7.5\ncache_read = 0.2\ncache_write_5m = 2.5\ncache_write_1h = 4.0\n";
    let scratch = Scratch::new("remove-hand-price");
    let path = scratch.file(&format!("{OPUS_OWN}{hand}"));
    let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
    panel.rebuild();
    let index = row_of(&panel, "my-hand-model");
    assert!(
        panel.views.row_data(index).unwrap().removable,
        "the × is not shown on the row that only [prices] lists"
    );
    panel.remove_model(index as i32);
    assert!(
        !panel
            .rows
            .borrow()
            .iter()
            .any(|row| row.model == "my-hand-model"),
        "the row is still in the list"
    );
    assert_eq!(panel.views.row_count(), 1);
    assert_eq!(panel.status.borrow().0, "Removed my-hand-model");
    assert!(panel.status.borrow().1);
    panel.autosave();
    panel.pending.stop();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("my-hand-model"), "{text}");
    for line in [
        "input = 5.0",
        "output = 25.0",
        "cache_read = 0.5",
        "cache_write_5m = 6.25",
        "cache_write_1h = 10.0",
    ] {
        assert!(
            text.contains(line),
            "opus price was rewritten, missing {line}: {text}"
        );
    }
    assert_eq!(
        prices_on_disk(&path).keys().collect::<Vec<_>>(),
        vec!["claude-opus-5"]
    );
    let (reopened, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
    reopened.rebuild();
    assert!(
        !reopened
            .rows
            .borrow()
            .iter()
            .any(|row| row.model == "my-hand-model"),
        "the removed model is listed again after reopening"
    );
}

#[test]
fn removing_a_row_that_was_added_but_never_saved_writes_nothing() {
    let scratch = Scratch::new("remove-unsaved-add");
    let path = scratch.file("session_filters = []\n");
    let (panel, events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
    panel.rebuild();
    panel.add_model("openrouter/x");
    let before = std::fs::read_to_string(&path).unwrap();
    let index = row_of(&panel, "openrouter/x");
    panel.remove_model(index as i32);
    assert_eq!(panel.status.borrow().0, "Removed openrouter/x");
    assert!(panel.status.borrow().1);
    panel.autosave();
    panel.pending.stop();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    assert_eq!(events.try_iter().count(), 0);
    assert!(
        !panel
            .rows
            .borrow()
            .iter()
            .any(|row| row.model == "openrouter/x"),
        "the added row is still in the list"
    );
    assert_eq!(panel.views.row_count(), 1);
}

#[test]
fn removing_a_row_keeps_another_rows_half_typed_text_and_error() {
    let scratch = Scratch::new("remove-keeps-edit");
    let path = scratch.file(&format!(
        "{OPUS_OWN}[prices.\"my-hand-model\"]\ninput = 1.5\n"
    ));
    let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
    panel.rebuild();
    let opus = row_of(&panel, "claude-opus-5");
    panel.rows.borrow_mut()[opus].fields[0] = "abc".to_string();
    let hand = row_of(&panel, "my-hand-model");
    panel.remove_model(hand as i32);
    panel.autosave();
    panel.pending.stop();
    let opus = row_of(&panel, "claude-opus-5");
    assert_eq!(
        panel.rows.borrow()[opus].fields[0],
        "abc",
        "the half-typed text of the other row was lost"
    );
    assert_eq!(
        panel.views.row_data(opus).unwrap().error,
        "Input: not a number; the last valid price stays in use"
    );
    let on_disk = prices_on_disk(&path);
    assert!(!on_disk.contains_key("my-hand-model"));
    assert_eq!(on_disk["claude-opus-5"], price(5.0, 25.0, 0.5, 6.25, 10.0));
}

const OWNED_HAND: &str = "[prices.\"my-hand-model\"]\ninput = 1.5\noutput = 7.5\ncache_read = 0.2\ncache_write_5m = 2.5\ncache_write_1h = 4.0\n";

fn settle(panel: &SettingsPanel) {
    panel.pending.stop();
    panel.autosave();
}

#[test]
fn a_removal_and_add_of_the_same_model_before_the_save_writes_no_all_zero_price() {
    let scratch = Scratch::new("remove-add-before-save");
    let path = scratch.file(&format!("{OPUS_OWN}{OWNED_HAND}"));
    let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
    panel.rebuild();
    panel.remove_model(row_of(&panel, "my-hand-model") as i32);
    panel.add_model("my-hand-model");
    panel.pending.stop();
    assert!(
        !prices_on_disk(&path).contains_key("my-hand-model"),
        "remove + Add wrote {:?}",
        prices_on_disk(&path).get("my-hand-model")
    );
    assert_eq!(
        panel.status.borrow().0,
        "Type the price for my-hand-model",
        "the re-added row reads differently than it does after a save"
    );
}

#[test]
fn a_removal_and_add_of_the_same_model_after_the_save_writes_nothing() {
    let scratch = Scratch::new("remove-add-after-save");
    let path = scratch.file(&format!("{OPUS_OWN}{OWNED_HAND}"));
    let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
    panel.rebuild();
    panel.remove_model(row_of(&panel, "my-hand-model") as i32);
    settle(&panel);
    panel.add_model("my-hand-model");
    panel.pending.stop();
    assert!(!prices_on_disk(&path).contains_key("my-hand-model"));
    assert_eq!(panel.status.borrow().0, "Type the price for my-hand-model");
}

#[test]
fn no_own_price_row_shows_a_removal_before_the_first_snapshot() {
    let scratch = Scratch::new("no-snapshot-removal");
    let path = scratch.file(OPUS_OWN);
    let loaded = config::load_settings(Some(&path));
    let (events, _received) = mpsc::channel();
    let panel = SettingsPanel::new(
        slint::Weak::default(),
        Rc::new(Cell::new(None)),
        Rc::new(RefCell::new(loaded.settings)),
        Some(path),
        events,
        Arc::new(Mutex::new(None)),
        ShareRingsHandle {
            switches: bridge::DisplaySwitches::from_settings(
                &Settings {
                    share_rings: ShareRings::Money,
                    share_period: SharePeriod::Week,
                    limit_ring: LimitRingMode::Both,
                    outer_ring: OuterRing::FiveHour,
                    time_mark: TimeMark::On,
                    ..Settings::default()
                },
                SpeedWindowSwitches::default(),
            ),
            clock: fixed_clock(),
            odometers: Rc::new(bridge::IslandOdometers::default()),
        },
    );
    panel.rebuild();
    assert!(
        !panel.rows.borrow()[row_of(&panel, "claude-opus-5")].removable,
        "with no snapshot yet every own price shows a ×, including the model in use"
    );
}

#[test]
fn flushing_the_pending_save_writes_the_removal_before_quit() {
    let scratch = Scratch::new("flush-on-quit");
    let path = scratch.file(&format!("{OPUS_OWN}{OWNED_HAND}"));
    let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
    panel.rebuild();
    panel.remove_model(row_of(&panel, "my-hand-model") as i32);
    assert!(panel.pending.running());
    assert!(prices_on_disk(&path).contains_key("my-hand-model"));
    panel.flush_pending();
    assert!(!panel.pending.running());
    assert!(!prices_on_disk(&path).contains_key("my-hand-model"));
}

#[test]
fn a_removal_is_saved_by_the_timer_without_the_window() {
    crate::test_platform::install();
    slint::platform::update_timers_and_animations();
    let scratch = Scratch::new("removal-timer");
    let path = scratch.file(&format!("{OPUS_OWN}{OWNED_HAND}"));
    let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
    panel.rebuild();
    panel.remove_model(row_of(&panel, "my-hand-model") as i32);
    assert!(panel.pending.running());
    assert!(prices_on_disk(&path).contains_key("my-hand-model"));
    std::thread::sleep(SAVE_AFTER + Duration::from_millis(200));
    slint::platform::update_timers_and_animations();
    assert!(!prices_on_disk(&path).contains_key("my-hand-model"));
}

#[test]
fn a_remove_and_add_while_the_file_is_broken_never_writes_an_all_zero_price() {
    let scratch = Scratch::new("readd-broken");
    let good = format!(
        "{OPUS_OWN}[prices.\"my-hand-model\"]\ninput = 1.5\noutput = 7.5\ncache_read = 0.2\ncache_write_5m = 2.5\ncache_write_1h = 4.0\n"
    );
    let path = scratch.file(&good);
    let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
    panel.rebuild();
    panel.remove_model(row_of(&panel, "my-hand-model") as i32);
    std::fs::write(&path, "this = = is not toml\n").unwrap();
    panel.add_model("my-hand-model");
    panel.pending.stop();
    std::fs::write(&path, &good).unwrap();
    let opus = row_of(&panel, "claude-opus-5");
    panel.edit(opus as i32, 0, "6".to_string());
    panel.pending.stop();
    panel.autosave();
    let on_disk = prices_on_disk(&path);
    assert_ne!(
        on_disk.get("my-hand-model"),
        Some(&ModelPrice {
            input: 0.0,
            output: 0.0,
            cache_read: 0.0,
            cache_write_5m: 0.0,
            cache_write_1h: 0.0,
            long_context: None,
        }),
        "a remove + Add made while the file was broken wrote an all-zero own price once it was fixed"
    );
}
