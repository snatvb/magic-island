use std::rc::Rc;

use slint::SharedString;

#[test]
fn the_island_window_keeps_its_open_width_while_the_update_button_grows() {
    let island = crate::test_platform::island_in_bundled_font();
    island.set_notch_gap(320.0);
    island.set_update_shown(true);
    island.set_update_enabled(true);
    island.set_update_label(SharedString::from("Update 0.2.0"));
    magic_island_ui_kit::test_platform::render_last_window(900, 300);
    let open_width = island.get_expanded_width();
    let resizes = Rc::new(std::cell::Cell::new(0));
    let counter = Rc::clone(&resizes);
    island.on_expanded_size_changed(move || counter.set(counter.get() + 1));
    for expansion in [0.0, 0.25, 0.5, 0.75, 1.0] {
        island.set_expansion(expansion);
        magic_island_ui_kit::test_platform::render_last_window(900, 300);
        assert_eq!(
            island.get_expanded_width(),
            open_width,
            "expansion {expansion}"
        );
    }
    assert!(open_width > 380.0, "{open_width}");
    assert_eq!(island.get_island_width(), open_width);
    assert_eq!(resizes.get(), 0);
}
