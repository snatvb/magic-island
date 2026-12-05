use super::*;
use crate::platform::Monitor;
use crate::settings_window::position::notch_available;
use crate::test_platform::monitor;
use magic_island_core::screen::ScreenRect;

#[test]
fn the_notch_is_offered_only_when_some_screen_has_a_camera() {
    let area = ScreenRect {
        left: 0,
        top: 0,
        right: 1728,
        bottom: 1117,
    };
    let camera = ScreenRect {
        left: 771,
        top: 0,
        right: 956,
        bottom: 32,
    };
    let notched = Monitor {
        camera: Some(camera),
        ..monitor("Built-in", area, true)
    };
    let plain = monitor("External", area, false);
    for (monitors, offered) in [
        (vec![notched.clone(), plain.clone()], true),
        (vec![plain], false),
        (vec![], false),
    ] {
        assert_eq!(notch_available(&monitors), offered, "{monitors:?}");
    }
}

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
