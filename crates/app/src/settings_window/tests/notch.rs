use super::*;

#[test]
fn the_notch_switch_moves_the_island_into_the_notch_and_back_to_the_top_center() {
    crate::test_platform::install();
    let scratch = Scratch::new("notch-switch");
    let path = scratch.file("show_speed = true\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    let window = AppWindow::new().expect("settings window on the software platform");
    panel.attach(&window);

    state(&window).invoke_notch_toggled(true);
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(saved.contains("mode = \"notch\""), "{saved}");
    assert_eq!(
        panel.settings.borrow().position,
        Position {
            monitor: None,
            placement: Placement::Notch,
        }
    );
    assert!(state(&window).get_notch_on());

    state(&window).invoke_notch_toggled(false);
    let back = Settings::from_toml(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(back.position, Position::default());
    assert!(!state(&window).get_notch_on());
}
