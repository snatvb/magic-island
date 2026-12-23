use super::*;
use magic_island_settings::{CHOICES, Refresh};

fn attached_panel(scratch: &Scratch, text: &str) -> (Rc<SettingsPanel>, PathBuf, AppWindow) {
    magic_island_ui_kit::test_platform::install();
    let path = scratch.file(text);
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    let window = AppWindow::new().expect("settings window on the software platform");
    window.set_page(Page::Settings);
    panel.attach(&window);
    (panel, path, window)
}

fn switch_indices(panel: &SettingsPanel) -> Vec<u8> {
    CHOICES
        .iter()
        .map(|choice| panel.speed.choices().index_of(choice.key()))
        .collect()
}

#[test]
fn every_registered_choice_saves_each_index_and_selects_its_segment() {
    let scratch = Scratch::new("registry-every-choice");
    for choice in CHOICES {
        let key = choice.key();
        let (panel, path, window) = attached_panel(&scratch, "session_filters = []\n");
        let mut index = 0u8;
        while let Some(word) = choice.word_at(index) {
            state(&window).invoke_choice_changed(key.into(), i32::from(index));
            let saved = std::fs::read_to_string(&path).unwrap();
            assert!(saved.contains(&format!("{key} = \"{word}\"")), "{saved}");
            assert_eq!(panel.speed.choices().index_of(key), index, "{key}");
            assert_eq!(choice_selected(&window, key), i32::from(index), "{key}");
            index += 1;
        }
    }
}

#[test]
fn an_unknown_key_or_an_index_past_the_options_changes_nothing() {
    let scratch = Scratch::new("registry-refused");
    let text = "session_filters = []\n";
    let (panel, path, window) = attached_panel(&scratch, text);
    let switches_before = switch_indices(&panel);
    let settings_before = panel.settings.borrow().clone();
    state(&window).invoke_choice_changed("no_such_choice".into(), 0);
    state(&window).invoke_choice_changed("share_rings".into(), -1);
    for choice in CHOICES {
        let past = choice.labels().len() as i32;
        state(&window).invoke_choice_changed(choice.key().into(), past);
    }
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    assert_eq!(switch_indices(&panel), switches_before);
    assert_eq!(*panel.settings.borrow(), settings_before);
    assert!(state(&window).get_status().is_empty());
}

#[test]
fn turning_the_panel_rings_off_dims_the_rings_period_and_cache_reads() {
    let scratch = Scratch::new("registry-share-dims");
    let (_panel, _path, window) = attached_panel(&scratch, "session_filters = []\n");
    for key in ["share_period", "ring_cache_reads"] {
        assert!(!choice_dimmed(&window, key), "{key}");
        state(&window).invoke_choice_changed("share_rings".into(), ShareRings::Off.index() as i32);
        assert!(choice_dimmed(&window, key), "{key}");
        state(&window)
            .invoke_choice_changed("share_rings".into(), ShareRings::Money.index() as i32);
        assert!(!choice_dimmed(&window, key), "{key}");
    }
}

#[test]
fn a_limit_ring_of_five_hour_dims_the_outer_ring() {
    let scratch = Scratch::new("registry-outer-dims");
    let (_panel, _path, window) = attached_panel(&scratch, "session_filters = []\n");
    assert!(!choice_dimmed(&window, "outer_ring"));
    state(&window)
        .invoke_choice_changed("limit_ring".into(), LimitRingMode::FiveHour.index() as i32);
    assert!(choice_dimmed(&window, "outer_ring"));
    state(&window).invoke_choice_changed("limit_ring".into(), LimitRingMode::Both.index() as i32);
    assert!(!choice_dimmed(&window, "outer_ring"));
}

#[test]
fn turning_the_speed_on_undims_the_three_speed_rows() {
    let scratch = Scratch::new("registry-speed-undims");
    let (_panel, _path, window) = attached_panel(&scratch, "session_filters = []\n");
    let speed_rows = [
        "island_speed_mode",
        "island_speed_window",
        "row_speed_window",
    ];
    for key in speed_rows {
        assert!(choice_dimmed(&window, key), "{key}");
    }
    state(&window).invoke_show_speed_changed(1);
    for key in speed_rows {
        assert!(!choice_dimmed(&window, key), "{key}");
    }
}

const PINNED_REFRESH: [(&str, Refresh); 20] = [
    ("period", Refresh::Rebuild),
    ("share_rings", Refresh::Redraw),
    ("share_period", Refresh::Redraw),
    ("ring_cache_reads", Refresh::Rebuild),
    ("limits_from", Refresh::Rebuild),
    ("limit_ring", Refresh::Redraw),
    ("outer_ring", Refresh::Redraw),
    ("share_window", Refresh::RedrawAndRebuild),
    ("time_mark", Refresh::Redraw),
    ("check_updates", Refresh::Redraw),
    ("update_channel", Refresh::Redraw),
    ("island_speed_mode", Refresh::RedrawAndRebuild),
    ("island_speed_window", Refresh::Rebuild),
    ("row_speed_window", Refresh::Rebuild),
    ("grok_name", Refresh::Redraw),
    ("machines_in_island", Refresh::Recount),
    ("machines_in_rows", Refresh::Recount),
    ("machines_in_totals", Refresh::Recount),
    ("machines_in_limits", Refresh::Redraw),
    ("machines_look", Refresh::Redraw),
];

fn pinned_refresh(key: &str) -> Option<Refresh> {
    PINNED_REFRESH
        .iter()
        .find(|(pinned, _)| *pinned == key)
        .map(|(_, refresh)| *refresh)
}

#[test]
fn every_registered_choice_refreshes_in_the_group_pinned_for_it() {
    assert_eq!(PINNED_REFRESH.len(), CHOICES.len());
    for choice in CHOICES {
        assert_eq!(
            pinned_refresh(choice.key()),
            Some(choice.refresh()),
            "{}",
            choice.key()
        );
    }
}

#[test]
fn a_choice_wakes_the_data_loop_exactly_for_the_groups_that_need_it() {
    let scratch = Scratch::new("registry-wake");
    for choice in CHOICES {
        magic_island_ui_kit::test_platform::install();
        let path = scratch.file("session_filters = []\n");
        let (panel, events) = started_island(&path, Some(path.clone()), &[]);
        let window = AppWindow::new().expect("settings window on the software platform");
        window.set_page(Page::Settings);
        panel.attach(&window);
        while events.try_recv().is_ok() {}
        state(&window).invoke_choice_changed(choice.key().into(), 0);
        let woke = events
            .try_iter()
            .any(|event| matches!(event, DataEvent::ViewChanged));
        assert_eq!(woke, choice.refresh().wakes_data(), "{}", choice.key());
    }
}

const SETTINGS_SLINT: &str = include_str!("../../../ui/settings.slint");
const SETTINGS_ISLAND_SLINT: &str = include_str!("../../../ui/settings_island.slint");
const LABS_SLINT: &str = include_str!("../../../ui/labs.slint");
const SETTINGS_LIMITS_SLINT: &str = include_str!("../../../ui/settings_limits.slint");

fn slint_choice_keys(source: &str) -> Vec<&str> {
    ["ChoiceSlot {", "ChoiceDropdown {"]
        .into_iter()
        .flat_map(|opening| source.match_indices(opening))
        .filter_map(|(at, _)| {
            let block = &source[at..];
            let block = &block[..block.find('}')?];
            block.split("key:").nth(1)?.split('"').nth(1)
        })
        .collect()
}

#[test]
fn every_slint_choice_control_names_a_registered_key_exactly_once() {
    let source =
        format!("{SETTINGS_SLINT}{SETTINGS_ISLAND_SLINT}{LABS_SLINT}{SETTINGS_LIMITS_SLINT}");
    let slint_keys = slint_choice_keys(&source);
    let registered: Vec<&str> = CHOICES.iter().map(|choice| choice.key()).collect();
    let missing: Vec<&str> = registered
        .iter()
        .copied()
        .filter(|key| !slint_keys.contains(key))
        .collect();
    let unknown: Vec<&str> = slint_keys
        .iter()
        .copied()
        .filter(|key| !registered.contains(key))
        .collect();
    let duplicated: Vec<&str> = slint_keys
        .iter()
        .enumerate()
        .filter(|(index, key)| slint_keys[..*index].contains(key))
        .map(|(_, key)| *key)
        .collect();
    assert!(
        missing.is_empty() && unknown.is_empty() && duplicated.is_empty(),
        "choice controls in the slint files: missing keys {missing:?}, unknown keys {unknown:?}, duplicated keys {duplicated:?}"
    );
}

fn page_holding(key: &str) -> Page {
    if slint_choice_keys(LABS_SLINT).contains(&key) {
        return Page::Labs;
    }
    if slint_choice_keys(SETTINGS_LIMITS_SLINT).contains(&key) {
        return Page::Appearance;
    }
    Page::Settings
}

#[test]
fn every_registered_choice_has_a_control_whose_pixels_follow_its_selection() {
    let scratch = Scratch::new("registry-draws");
    let (panel, _path, window) = attached_panel(
        &scratch,
        "session_filters = []\n[sync]\nconnect = [\"mac\"]\n",
    );
    panel.watch_machines(true);
    let rows = state(&window).get_choices();
    for page in [Page::Settings, Page::Labs, Page::Appearance] {
        window.set_page(page);
        let before = magic_island_ui_kit::test_platform::render_last_window_to_buffer(880, 2600);
        for row in 0..rows.row_count() {
            let original = rows.row_data(row).expect("a choice row");
            let key = original.key.to_string();
            if page_holding(&key) != page {
                continue;
            }
            let options = original.options.row_count() as i32;
            let mut moved = original.clone();
            moved.selected = (original.selected + 1) % options;
            rows.set_row_data(row, moved);
            let after = magic_island_ui_kit::test_platform::render_last_window_to_buffer(880, 2600);
            rows.set_row_data(row, original);
            assert!(
                before != after,
                "the control for {key} did not change when its selection moved"
            );
        }
    }
}
