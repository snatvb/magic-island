use super::*;
use magic_island_core::settings::CHOICES;

fn attached_panel(scratch: &Scratch, text: &str) -> (Rc<SettingsPanel>, PathBuf, AppWindow) {
    crate::test_platform::install();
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
        .map(|choice| panel.rings.switches.speed.choices().index_of(choice.key()))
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
            assert_eq!(
                panel.rings.switches.speed.choices().index_of(key),
                index,
                "{key}"
            );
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
fn turning_the_panel_rings_off_dims_the_rings_period() {
    let scratch = Scratch::new("registry-share-dims");
    let (_panel, _path, window) = attached_panel(&scratch, "session_filters = []\n");
    assert!(!choice_dimmed(&window, "share_period"));
    state(&window).invoke_choice_changed("share_rings".into(), ShareRings::Off.index() as i32);
    assert!(choice_dimmed(&window, "share_period"));
    state(&window).invoke_choice_changed("share_rings".into(), ShareRings::Money.index() as i32);
    assert!(!choice_dimmed(&window, "share_period"));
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

const SNAPSHOT_REBUILDS: [&str; 6] = [
    "period",
    "limits_from",
    "share_window",
    "island_speed_mode",
    "island_speed_window",
    "row_speed_window",
];

#[test]
fn a_choice_wakes_the_data_loop_exactly_when_it_rebuilds_the_snapshot() {
    let scratch = Scratch::new("registry-wake");
    for choice in CHOICES {
        crate::test_platform::install();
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
        assert_eq!(
            choice.rebuilds_snapshot(),
            SNAPSHOT_REBUILDS.contains(&choice.key()),
            "{}",
            choice.key()
        );
        assert_eq!(woke, choice.rebuilds_snapshot(), "{}", choice.key());
    }
}
