use super::*;

#[test]
fn the_segmented_control_follows_the_choice_at_once() {
    crate::test_platform::install();
    let scratch = Scratch::new("segmented-follow");
    let path = scratch.file("session_filters = []\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    let window = AppWindow::new().expect("settings window on the software platform");
    window.set_page(Page::Settings);
    panel.attach(&window);
    assert_eq!(
        choice_selected(&window, "share_rings"),
        ShareRings::Money.index() as i32
    );
    state(&window).invoke_choice_changed("share_rings".into(), 0);
    assert_eq!(
        panel
            .rings
            .switches
            .speed
            .choices()
            .get(&SHARE_RINGS)
            .index(),
        0
    );
    assert_eq!(
        Settings::from_toml(&std::fs::read_to_string(&path).unwrap())
            .unwrap()
            .share_rings,
        ShareRings::Off
    );
    assert_eq!(
        choice_selected(&window, "share_rings"),
        0,
        "the rings are Off and saved, but the control still highlights Money"
    );
}

#[test]
fn each_segment_selects_its_mode_and_the_control_starts_at_the_saved_one() {
    crate::test_platform::install();
    let scratch = Scratch::new("segments-start-at-saved");
    let path = scratch.file("share_rings = \"off\"\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    let window = AppWindow::new().expect("settings window on the software platform");
    window.set_page(Page::Settings);
    panel.attach(&window);
    assert_eq!(
        choice_selected(&window, "share_rings"),
        0,
        "the file says Off and the control starts elsewhere"
    );
    for (index, mode, word) in [
        (1, ShareRings::Money, "money"),
        (2, ShareRings::Tokens, "tokens"),
        (0, ShareRings::Off, "off"),
    ] {
        state(&window).invoke_choice_changed("share_rings".into(), index);
        assert_eq!(panel.settings.borrow().share_rings, mode, "segment {index}");
        assert_eq!(
            panel.rings.switches.speed.choices().get(&SHARE_RINGS),
            mode,
            "segment {index}"
        );
        assert_eq!(
            choice_selected(&window, "share_rings"),
            index,
            "segment {index} did not move the highlight"
        );
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.contains(&format!("share_rings = \"{word}\"")),
            "segment {index}: {text}"
        );
        assert_eq!(
            Settings::from_toml(&text).unwrap().share_rings,
            mode,
            "segment {index}"
        );
    }
}

#[test]
fn the_period_control_offers_thirty_days_and_saves_that_choice() {
    crate::test_platform::install();
    let scratch = Scratch::new("period-thirty-days");
    let path = scratch.file("session_filters = []\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    let window = AppWindow::new().expect("settings window on the software platform");
    window.set_page(Page::Settings);
    panel.attach(&window);
    assert_eq!(
        choice_selected(&window, "share_period"),
        SharePeriod::Week.index() as i32
    );
    assert_eq!(
        choice_options(&window, "share_period")
            .iter()
            .map(|text| text.to_string())
            .collect::<Vec<String>>(),
        vec![
            "Today".to_string(),
            "7 days".to_string(),
            "30 days".to_string()
        ]
    );
    state(&window).invoke_choice_changed("share_period".into(), 2);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("share_period = \"month\""), "{text}");
    assert_eq!(
        choice_selected(&window, "share_period"),
        2,
        "the period is on 30 days and saved, but the control still highlights Week"
    );
    assert_eq!(
        Settings::from_toml(&text).unwrap().share_period,
        SharePeriod::Month
    );
}

#[test]
fn the_period_control_goes_dim_while_the_rings_are_off() {
    crate::test_platform::install();
    let scratch = Scratch::new("period-dimmed");
    let path = scratch.file("session_filters = []\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    let window = AppWindow::new().expect("settings window on the software platform");
    window.set_page(Page::Settings);
    panel.attach(&window);
    assert!(
        !choice_dimmed(&window, "share_period"),
        "Period starts dim although the rings are on"
    );
    state(&window).invoke_choice_changed("share_rings".into(), 0);
    assert!(
        choice_dimmed(&window, "share_period"),
        "Period stays live while the rings are Off"
    );
    state(&window).invoke_choice_changed("share_rings".into(), 2);
    assert!(
        !choice_dimmed(&window, "share_period"),
        "Period stayed dim after the rings came back"
    );
}

fn period_segment_x(window: &AppWindow, index: f32) -> f32 {
    segment_x(
        window.get_period_control_x(),
        window.get_period_control_width(),
        SharePeriod::ALL.len() as f32,
        index,
    )
}

fn outer_segment_x(window: &AppWindow, index: f32) -> f32 {
    segment_x(
        window.get_outer_control_x(),
        window.get_outer_control_width(),
        OuterRing::ALL.len() as f32,
        index,
    )
}

fn island_window_segment_x(window: &AppWindow, index: f32) -> f32 {
    segment_x(
        window.get_island_window_control_x(),
        window.get_island_window_control_width(),
        SpeedWindow::ALL.len() as f32,
        index,
    )
}

fn period_row_y(window: &AppWindow, panel: &SettingsPanel) -> Option<f32> {
    let x = period_segment_x(window, 2.0);
    for step in 0..400 {
        let y = 80.0 + step as f32 * 2.0;
        click(window, x, y);
        if panel.settings.borrow().share_rings != ShareRings::Money {
            state(window)
                .invoke_choice_changed("share_rings".into(), ShareRings::Money.index() as i32);
        }
        if panel.settings.borrow().share_period == SharePeriod::Month {
            return Some(y);
        }
    }
    None
}

#[test]
fn the_controls_start_at_the_values_an_old_file_migrates_to() {
    crate::test_platform::install();
    for (text, rings, period, dimmed) in [
        ("share_rings = \"today\"\n", 1, 0, false),
        ("share_rings = \"month\"\n", 1, 2, false),
        ("share_rings = \"off\"\n", 0, 1, true),
        (
            "share_rings = \"off\"\nshare_period = \"month\"\n",
            0,
            2,
            true,
        ),
        (
            "share_rings = \"tokens\"\nshare_period = \"today\"\n",
            2,
            0,
            false,
        ),
        (
            "share_rings = \"week\"\nshare_period = \"today\"\n",
            1,
            0,
            false,
        ),
        ("", 1, 1, false),
    ] {
        let scratch = Scratch::new("k9-start");
        let path = scratch.file(text);
        let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
        let window = AppWindow::new().expect("settings window on the software platform");
        window.set_page(Page::Settings);
        panel.attach(&window);
        assert_eq!(
            (
                choice_selected(&window, "share_rings"),
                choice_selected(&window, "share_period"),
                choice_dimmed(&window, "share_period")
            ),
            (rings, period, dimmed),
            "{text:?}"
        );
    }
}

#[test]
fn a_click_on_the_dimmed_period_control_changes_nothing() {
    crate::test_platform::install();
    let scratch = Scratch::new("k9-period-click");
    let path = scratch.file("session_filters = []\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    let window = AppWindow::new().expect("settings window on the software platform");
    window.set_page(Page::Settings);
    panel.attach(&window);
    crate::test_platform::render_last_window(720, 900);
    let y = period_row_y(&window, &panel).expect("a click reaches the Period control");
    click(&window, period_segment_x(&window, 0.0), y);
    let live = panel.settings.borrow().share_period;
    state(&window).invoke_choice_changed("share_rings".into(), ShareRings::Off.index() as i32);
    state(&window).invoke_choice_changed("share_period".into(), SharePeriod::Month.index() as i32);
    let before_off = std::fs::read_to_string(&path).unwrap();
    crate::test_platform::render_last_window(720, 800);
    click(&window, period_segment_x(&window, 0.0), y);
    let dimmed = panel.settings.borrow().share_period;
    let after_off = std::fs::read_to_string(&path).unwrap();
    assert_eq!(live, SharePeriod::Today, "the control click did not land");
    assert_eq!(dimmed, SharePeriod::Month, "a dimmed Period took a click");
    assert_eq!(before_off, after_off, "a click on the dimmed control saved");
}

fn outer_row_y(window: &AppWindow, panel: &SettingsPanel) -> Option<f32> {
    let x = outer_segment_x(window, 1.0);
    for step in 0..200 {
        let y = 40.0 + step as f32 * 2.0;
        click(window, x, y);
        if panel.settings.borrow().limit_ring != LimitRingMode::Both {
            state(window)
                .invoke_choice_changed("limit_ring".into(), LimitRingMode::Both.index() as i32);
        }
        if panel.settings.borrow().outer_ring == OuterRing::Week {
            return Some(y);
        }
    }
    None
}

#[test]
fn a_click_on_the_dimmed_outer_ring_control_changes_nothing() {
    crate::test_platform::install();
    let scratch = Scratch::new("k10-outer-click");
    let path = scratch.file("session_filters = []\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    let window = AppWindow::new().expect("settings window on the software platform");
    window.set_page(Page::Settings);
    panel.attach(&window);
    crate::test_platform::render_last_window(720, 640);
    let y = outer_row_y(&window, &panel).expect("a click reaches the Outer ring control");
    click(&window, outer_segment_x(&window, 0.0), y);
    let live = panel.settings.borrow().outer_ring;
    state(&window).invoke_choice_changed("outer_ring".into(), OuterRing::Week.index() as i32);
    state(&window).invoke_choice_changed("limit_ring".into(), LimitRingMode::Fuller.index() as i32);
    let before = std::fs::read_to_string(&path).unwrap();
    crate::test_platform::render_last_window(720, 640);
    click(&window, outer_segment_x(&window, 0.0), y);
    let dimmed = panel.settings.borrow().outer_ring;
    let after = std::fs::read_to_string(&path).unwrap();
    assert_eq!(live, OuterRing::FiveHour, "the live click did not land");
    assert_eq!(dimmed, OuterRing::Week, "a dimmed Outer ring took a click");
    assert_eq!(before, after, "a click on the dimmed control saved");
}

fn island_window_row_y(window: &AppWindow, panel: &SettingsPanel) -> Option<f32> {
    let x = island_window_segment_x(window, 5.0);
    for step in 0..300 {
        let y = 40.0 + step as f32 * 2.0;
        click(window, x, y);
        keep_island_window_live(window, panel);
        if panel
            .rings
            .switches
            .speed
            .choices()
            .get(&ISLAND_SPEED_WINDOW)
            == SpeedWindow::M5
        {
            return Some(y);
        }
    }
    None
}

fn keep_island_window_live(window: &AppWindow, panel: &SettingsPanel) {
    if panel.settings.borrow().island_speed_mode == IslandSpeedMode::Combined {
        state(window).invoke_choice_changed(
            "island_speed_mode".into(),
            IslandSpeedMode::Throughput.index() as i32,
        );
    }
    if !panel.settings.borrow().show_speed {
        state(window).invoke_show_speed_changed(1);
    }
}

fn island_window_row_y_at(window: &AppWindow, panel: &SettingsPanel, x: f32) -> Option<f32> {
    for step in 0..300 {
        let y = 40.0 + step as f32 * 2.0;
        click(window, x, y);
        keep_island_window_live(window, panel);
        if panel
            .rings
            .switches
            .speed
            .choices()
            .get(&ISLAND_SPEED_WINDOW)
            == SpeedWindow::M5
        {
            return Some(y);
        }
    }
    None
}

fn window_options(list: slint::ModelRc<slint::SharedString>) -> Vec<String> {
    list.iter().map(|text| text.to_string()).collect()
}

#[test]
fn the_speed_window_controls_offer_the_five_second_choice_first() {
    crate::test_platform::install();
    let scratch = Scratch::new("speed-windows-options");
    let path = scratch.file("session_filters = []\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    let window = AppWindow::new().expect("settings window on the software platform");
    window.set_page(Page::Settings);
    panel.attach(&window);
    let expected = vec!["5 s", "15 s", "30 s", "60 s", "2 m", "5 m"];
    assert_eq!(
        window_options(choice_options(&window, "island_speed_window")),
        expected
    );
    assert_eq!(
        window_options(choice_options(&window, "row_speed_window")),
        expected
    );
}

#[test]
fn the_island_window_row_fits_the_minimum_width_and_a_click_on_the_five_second_segment_saves_5s() {
    crate::test_platform::install();
    let scratch = Scratch::new("speed-windows-5s-click");
    let path = scratch.file("show_speed = true\nsession_filters = []\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    let window = AppWindow::new().expect("settings window on the software platform");
    window.set_page(Page::Settings);
    panel.attach(&window);
    crate::test_platform::render_last_window(SIDEBAR_WIDTH + 560, 680);
    let y = island_window_row_y_at(&window, &panel, island_window_segment_x(&window, 5.0))
        .expect("the last segment of the Island window control is clickable at the minimum width");
    click(&window, island_window_segment_x(&window, 0.0), y);
    let chosen = panel
        .settings
        .borrow()
        .island_speed_window
        .word()
        .to_string();
    let saved = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        chosen, "5s",
        "the first segment of the Island window control is not 5 s"
    );
    assert!(
        saved.contains("island_speed_window = \"5s\""),
        "the click did not save the 5 s window: {saved}"
    );
}

#[test]
fn a_click_on_a_dimmed_speed_window_control_changes_nothing() {
    crate::test_platform::install();
    let scratch = Scratch::new("speed-windows-click");
    let path = scratch.file("show_speed = true\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    let window = AppWindow::new().expect("settings window on the software platform");
    window.set_page(Page::Settings);
    panel.attach(&window);
    crate::test_platform::render_last_window(720, 640);
    let y =
        island_window_row_y(&window, &panel).expect("a click reaches the Island window control");
    click(&window, island_window_segment_x(&window, 0.0), y);
    let landed = panel.settings.borrow().island_speed_window;
    assert_ne!(landed, SpeedWindow::M5, "the live click did not land");
    state(&window).invoke_show_speed_changed(0);
    let before = std::fs::read_to_string(&path).unwrap();
    crate::test_platform::render_last_window(720, 640);
    click(&window, island_window_segment_x(&window, 0.0), y);
    let dimmed = panel.settings.borrow().island_speed_window;
    let after = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        dimmed, landed,
        "a dimmed Island window control took a click"
    );
    assert_eq!(before, after, "a click on the dimmed control saved");
}
