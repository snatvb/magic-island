use super::*;

#[test]
fn choosing_a_font_saves_it_and_applies_it_to_the_island_at_once() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let scratch = Scratch::new("font-choice");
    let path = scratch.file("show_speed = true\n");
    let (events, _received) = mpsc::channel();
    let panel = panel_on_island(
        IslandParts {
            island: island.as_weak(),
            placed: Rc::new(Cell::new(None)),
            switches: bridge::DisplaySwitches::new(SpeedWindowSwitches::default()),
            clock: fixed_clock(),
            odometers: Rc::new(bridge::IslandOdometers::default()),
        },
        Rc::new(RefCell::new(Settings::default())),
        Some(path.clone()),
        events,
        Arc::new(Mutex::new(Some(snapshot_with(&[])))),
    );
    let window = AppWindow::new().expect("settings window on the software platform");
    panel.attach(&window);
    state(&window).set_font_options(options(&["Default", "Inter", "Arial"]));

    state(&window).invoke_font_chosen(1);
    assert_eq!(
        island
            .global::<magic_island_ui_island::AppFont>()
            .get_family(),
        "Inter"
    );
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(saved.contains("font = \"Inter\""), "{saved}");

    state(&window).invoke_font_chosen(0);
    assert_eq!(
        island
            .global::<magic_island_ui_island::AppFont>()
            .get_family(),
        ""
    );
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(!saved.contains("font"), "{saved}");
}

fn options(names: &[&str]) -> ModelRc<SharedString> {
    let names: Vec<SharedString> = names.iter().map(|name| SharedString::from(*name)).collect();
    ModelRc::from(Rc::new(VecModel::from(names)))
}
