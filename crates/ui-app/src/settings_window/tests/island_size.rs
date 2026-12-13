use super::*;

#[test]
fn the_island_size_control_starts_at_the_os_default_and_saves_a_click() {
    magic_island_ui_kit::test_platform::install();
    let scratch = Scratch::new("island-size");
    let path = scratch.file("show_speed = true\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    let window = AppWindow::new().expect("settings window on the software platform");
    window.set_page(Page::Appearance);
    panel.attach(&window);
    assert_eq!(
        state(&window).get_island_size(),
        offered_index(magic_island_ui_kit::platform::DEFAULT_ISLAND_SIZE),
        "the file says nothing, so the control starts at the OS default"
    );
    state(&window).invoke_island_size_changed(offered_index(IslandSize::P75));
    assert_eq!(panel.settings.borrow().island_size, Some(IslandSize::P75));
    assert_eq!(
        state(&window).get_island_size(),
        offered_index(IslandSize::P75),
        "the control did not keep the clicked size"
    );
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(saved.contains("island_size = \"75%\""), "{saved}");
}

fn offered_index(size: IslandSize) -> i32 {
    magic_island_ui_kit::platform::ISLAND_SIZES
        .iter()
        .position(|offered| *offered == size)
        .unwrap() as i32
}
