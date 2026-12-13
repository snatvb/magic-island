use super::*;

#[test]
fn the_menu_bar_switch_moves_the_island_into_the_menu_bar_and_back_to_the_top_center() {
    magic_island_ui_kit::test_platform::install();
    let scratch = Scratch::new("menu-bar-switch");
    let path = scratch.file("show_speed = true\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    let window = AppWindow::new().expect("settings window on the software platform");
    panel.attach(&window);

    state(&window).invoke_menu_bar_toggled(true);
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(saved.contains("mode = \"menu-bar\""), "{saved}");
    assert_eq!(
        panel.settings.borrow().position,
        Position {
            monitor: None,
            placement: Placement::MenuBar,
        }
    );
    assert!(state(&window).get_menu_bar_on());

    state(&window).invoke_menu_bar_toggled(false);
    let back = Settings::from_toml(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(back.position, Position::default());
    assert!(!state(&window).get_menu_bar_on());
}

#[test]
fn the_menu_bar_switch_follows_the_settings_when_the_window_opens() {
    magic_island_ui_kit::test_platform::install();
    let scratch = Scratch::new("menu-bar-open");
    let path = scratch.file("show_speed = true\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    let window = AppWindow::new().expect("settings window on the software platform");
    panel.attach(&window);
    assert!(!state(&window).get_menu_bar_on());

    panel.settings.borrow_mut().position = Position {
        monitor: None,
        placement: Placement::MenuBar,
    };
    panel.open();
    assert!(state(&window).get_menu_bar_on());
}
