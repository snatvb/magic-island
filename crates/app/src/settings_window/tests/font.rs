use super::*;
use crate::AppFont;

#[test]
fn choosing_a_font_saves_it_and_applies_it_to_the_island_at_once() {
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let scratch = Scratch::new("font-choice");
    let path = scratch.file("show_speed = true\n");
    let (events, _received) = mpsc::channel();
    let panel = SettingsPanel::new(
        island.as_weak(),
        Rc::new(Cell::new(None)),
        Rc::new(RefCell::new(Settings::default())),
        Some(path.clone()),
        events,
        Arc::new(Mutex::new(Some(snapshot_with(&[])))),
        ShareRingsHandle {
            switches: bridge::DisplaySwitches::from_settings(
                &Settings::default(),
                SpeedWindowSwitches::default(),
            ),
            clock: fixed_clock(),
            odometers: Rc::new(bridge::IslandOdometers::default()),
        },
    );
    let window = AppWindow::new().expect("settings window on the software platform");
    panel.attach(&window);
    state(&window).set_font_options(options(&["Default", "Inter", "Arial"]));

    state(&window).invoke_font_chosen(1);
    assert_eq!(island.global::<AppFont>().get_family(), "Inter");
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(saved.contains("font = \"Inter\""), "{saved}");

    state(&window).invoke_font_chosen(0);
    assert_eq!(island.global::<AppFont>().get_family(), "");
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(!saved.contains("font"), "{saved}");
}

fn options(names: &[&str]) -> ModelRc<SharedString> {
    let names: Vec<SharedString> = names.iter().map(|name| SharedString::from(*name)).collect();
    ModelRc::from(Rc::new(VecModel::from(names)))
}
