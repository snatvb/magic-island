use super::*;

#[test]
fn the_speed_window_controls_start_at_the_saved_choices_and_save_their_clicks() {
    crate::test_platform::install();
    let scratch = Scratch::new("speed-windows");
    let path = scratch
        .file("show_speed = true\nisland_speed_window = \"15s\"\nrow_speed_window = \"2m\"\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    let window = AppWindow::new().expect("settings window on the software platform");
    window.set_page(Page::Settings);
    panel.attach(&window);
    assert_eq!(
        state(&window).get_island_window(),
        SpeedWindow::S15.index() as i32,
        "the file says 15 s and the island window control starts elsewhere"
    );
    assert_eq!(
        state(&window).get_row_window(),
        SpeedWindow::M2.index() as i32,
        "the file says 2 m and the row control starts elsewhere"
    );
    assert!(
        !state(&window).get_island_window_dimmed(),
        "the island window control is dim while the speed is on"
    );
    assert!(
        !state(&window).get_row_window_dimmed(),
        "the row window control is dim while the speed is on"
    );
    state(&window).invoke_island_window_changed(SpeedWindow::M5.index() as i32);
    assert_eq!(panel.settings.borrow().island_speed_window, SpeedWindow::M5);
    assert_eq!(
        panel
            .rings
            .switches
            .speed
            .choices()
            .get(&ISLAND_SPEED_WINDOW),
        SpeedWindow::M5
    );
    state(&window).invoke_row_window_changed(SpeedWindow::S30.index() as i32);
    assert_eq!(panel.settings.borrow().row_speed_window, SpeedWindow::S30);
    assert_eq!(
        panel.rings.switches.speed.choices().get(&ROW_SPEED_WINDOW),
        SpeedWindow::S30
    );
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("island_speed_window = \"5m\""), "{text}");
    assert!(text.contains("row_speed_window = \"30s\""), "{text}");
    assert!(text.contains("show_speed = true"), "{text}");
    assert_eq!(text.matches("island_speed_window").count(), 1, "{text}");
    assert_eq!(text.matches("row_speed_window").count(), 1, "{text}");
    assert_eq!(
        state(&window).get_island_window(),
        SpeedWindow::M5.index() as i32,
        "the island window control did not move the highlight"
    );
    assert_eq!(
        state(&window).get_row_window(),
        SpeedWindow::S30.index() as i32,
        "the row control did not move the highlight"
    );
}

#[test]
fn the_speed_window_controls_go_dim_while_the_speed_is_off() {
    crate::test_platform::install();
    let scratch = Scratch::new("speed-windows-dimmed");
    let path = scratch.file("session_filters = []\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    let window = AppWindow::new().expect("settings window on the software platform");
    window.set_page(Page::Settings);
    panel.attach(&window);
    assert!(
        state(&window).get_island_window_dimmed(),
        "the island window control is live although the speed is off"
    );
    assert!(
        state(&window).get_row_window_dimmed(),
        "the row window control is live although the speed is off"
    );
    state(&window).invoke_show_speed_changed(1);
    assert!(
        !state(&window).get_island_window_dimmed(),
        "the island window control stayed dim after the speed went on"
    );
    assert!(
        !state(&window).get_row_window_dimmed(),
        "the row window control stayed dim after the speed went on"
    );
    state(&window).invoke_show_speed_changed(0);
    assert!(
        state(&window).get_island_window_dimmed(),
        "the island window control stayed live after the speed went off"
    );
    assert!(
        state(&window).get_row_window_dimmed(),
        "the row window control stayed live after the speed went off"
    );
}

#[test]
fn the_speed_window_controls_default_to_60s_and_5m_when_the_file_says_nothing() {
    crate::test_platform::install();
    let scratch = Scratch::new("speed-windows-default");
    let path = scratch.file("session_filters = []\nshow_speed = true\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    let window = AppWindow::new().expect("settings window on the software platform");
    window.set_page(Page::Settings);
    panel.attach(&window);
    assert_eq!(
        state(&window).get_island_window(),
        SpeedWindow::M1.index() as i32
    );
    assert_eq!(
        state(&window).get_row_window(),
        SpeedWindow::M5.index() as i32
    );
}

#[test]
fn a_segment_index_out_of_reach_falls_back_to_the_control_default() {
    crate::test_platform::install();
    let scratch = Scratch::new("speed-windows-unknown-index");
    let path = scratch.file("show_speed = true\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    let window = AppWindow::new().expect("settings window on the software platform");
    window.set_page(Page::Settings);
    panel.attach(&window);
    state(&window).invoke_island_window_changed(SpeedWindow::S5.index() as i32);
    state(&window).invoke_row_window_changed(SpeedWindow::S5.index() as i32);
    state(&window).invoke_island_window_changed(SpeedWindow::ALL.len() as i32);
    assert_eq!(
        panel.settings.borrow().island_speed_window,
        SpeedWindow::M1,
        "an unknown island index did not fall back to 60 s"
    );
    assert_eq!(
        panel
            .rings
            .switches
            .speed
            .choices()
            .get(&ISLAND_SPEED_WINDOW),
        SpeedWindow::M1
    );
    assert_eq!(
        state(&window).get_island_window(),
        SpeedWindow::M1.index() as i32
    );
    state(&window).invoke_row_window_changed(SpeedWindow::ALL.len() as i32);
    assert_eq!(
        panel.settings.borrow().row_speed_window,
        SpeedWindow::M5,
        "an unknown row index did not fall back to 5 m"
    );
    assert_eq!(
        panel.rings.switches.speed.choices().get(&ROW_SPEED_WINDOW),
        SpeedWindow::M5
    );
    assert_eq!(
        state(&window).get_row_window(),
        SpeedWindow::M5.index() as i32
    );
    state(&window).invoke_island_window_changed(-1);
    assert_eq!(
        panel.settings.borrow().island_speed_window,
        SpeedWindow::M1,
        "a negative island index chose the first segment instead of the default"
    );
    state(&window).invoke_row_window_changed(-1);
    assert_eq!(
        panel.settings.borrow().row_speed_window,
        SpeedWindow::M5,
        "a negative row index chose the first segment instead of the default"
    );
    state(&window).invoke_share_rings_changed(ShareRings::Tokens.index() as i32);
    state(&window).invoke_share_rings_changed(-1);
    assert_eq!(
        panel.settings.borrow().share_rings,
        ShareRings::Money,
        "a negative rings index chose the first segment instead of the default"
    );
    assert_eq!(
        panel.rings.switches.speed.choices().get(&SHARE_RINGS),
        ShareRings::Money
    );
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(
        text.contains("island_speed_window = \"60s\""),
        "the fallback did not save: {text}"
    );
    assert!(
        text.contains("row_speed_window = \"5m\""),
        "the fallback did not save: {text}"
    );
}

#[test]
fn the_island_speed_control_starts_at_the_saved_choice_and_saves_on_a_click() {
    crate::test_platform::install();
    let scratch = Scratch::new("speed-mode-save");
    let path = scratch.file("show_speed = true\nisland_speed_mode = \"combined\"\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    let window = AppWindow::new().expect("settings window on the software platform");
    window.set_page(Page::Settings);
    panel.attach(&window);
    assert_eq!(
        state(&window).get_island_speed_mode(),
        IslandSpeedMode::Combined.index() as i32,
        "the file says Combined and the control starts elsewhere"
    );
    assert!(
        !state(&window).get_island_speed_mode_dimmed(),
        "the island speed control is dim while the speed is on"
    );
    assert!(
        !state(&window).get_island_window_dimmed(),
        "the island window is dim although Combined sums the speeds over it"
    );
    assert!(
        !state(&window).get_row_window_dimmed(),
        "the row window control is dim although Combined reads it"
    );
    state(&window).invoke_island_speed_mode_changed(IslandSpeedMode::Throughput.index() as i32);
    assert_eq!(
        panel.settings.borrow().island_speed_mode,
        IslandSpeedMode::Throughput
    );
    assert_eq!(
        panel.rings.switches.speed.choices().get(&ISLAND_SPEED_MODE),
        IslandSpeedMode::Throughput
    );
    assert!(
        !state(&window).get_island_window_dimmed(),
        "the island window stayed dim after the mode went back to Throughput"
    );
    assert_eq!(
        state(&window).get_island_speed_mode(),
        IslandSpeedMode::Throughput.index() as i32,
        "the control did not move the highlight"
    );
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(
        text.contains("island_speed_mode = \"throughput\""),
        "{text}"
    );
    assert_eq!(text.matches("island_speed_mode").count(), 1, "{text}");
    assert!(text.contains("show_speed = true"), "{text}");
    assert_eq!(panel.status.borrow().0, "✓ Saved");
}

fn assert_woken(events: &mpsc::Receiver<DataEvent>) {
    let sent = events.try_iter().collect::<Vec<_>>();
    assert!(
        sent.contains(&DataEvent::ViewChanged),
        "a click on a speed control did not wake the data loop: {sent:?}"
    );
}

#[test]
fn the_speed_controls_wake_the_data_loop() {
    crate::test_platform::install();
    let scratch = Scratch::new("speed-wake");
    let path = scratch.file("session_filters = []\nshow_speed = true\n");
    let (panel, events) = started_island(&path, Some(path.clone()), &[]);
    let window = AppWindow::new().expect("settings window on the software platform");
    window.set_page(Page::Settings);
    panel.attach(&window);
    state(&window).invoke_show_speed_changed(0);
    assert_woken(&events);
    state(&window).invoke_show_speed_changed(1);
    assert_woken(&events);
    state(&window).invoke_island_speed_mode_changed(IslandSpeedMode::Combined.index() as i32);
    assert_woken(&events);
    state(&window).invoke_island_window_changed(SpeedWindow::S15.index() as i32);
    assert_woken(&events);
    state(&window).invoke_row_window_changed(SpeedWindow::S30.index() as i32);
    assert_woken(&events);
}

#[test]
fn the_island_speed_control_is_dim_and_inert_while_the_speed_is_off() {
    crate::test_platform::install();
    let scratch = Scratch::new("speed-mode-inert");
    let path = scratch.file("session_filters = []\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    let window = AppWindow::new().expect("settings window on the software platform");
    window.set_page(Page::Settings);
    panel.attach(&window);
    assert!(
        state(&window).get_island_speed_mode_dimmed(),
        "the island speed control is live although the speed is off"
    );
    state(&window).invoke_show_speed_changed(1);
    crate::test_platform::render_last_window(720, 640);
    let y = speed_mode_row_y(&window, &panel).expect("a click reaches the Island speed control");
    assert!(!state(&window).get_island_speed_mode_dimmed());
    click(&window, speed_mode_segment_x(&window, 1.0), y);
    assert_eq!(
        panel.settings.borrow().island_speed_mode,
        IslandSpeedMode::Combined,
        "a live click on the second segment did not choose Combined"
    );
    state(&window).invoke_show_speed_changed(0);
    let before = std::fs::read_to_string(&path).unwrap();
    crate::test_platform::render_last_window(720, 640);
    click(&window, speed_mode_segment_x(&window, 0.0), y);
    assert_eq!(
        panel.settings.borrow().island_speed_mode,
        IslandSpeedMode::Combined,
        "a dimmed Island speed control took a click"
    );
    let after = std::fs::read_to_string(&path).unwrap();
    assert_eq!(before, after, "a click on the dimmed control saved");
}

fn speed_mode_row_y(window: &AppWindow, panel: &SettingsPanel) -> Option<f32> {
    let x = speed_mode_segment_x(window, 1.0);
    for step in 0..240 {
        let y = 40.0 + step as f32 * 2.0;
        click(window, x, y);
        if !panel.settings.borrow().show_speed {
            state(window).invoke_show_speed_changed(1);
        }
        if panel.settings.borrow().island_speed_mode == IslandSpeedMode::Combined {
            state(window)
                .invoke_island_speed_mode_changed(IslandSpeedMode::Throughput.index() as i32);
            return Some(y);
        }
    }
    None
}
