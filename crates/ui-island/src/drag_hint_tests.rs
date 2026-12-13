use crate::test_platform::island_in_bundled_font;
use magic_island_ui_kit::test_platform::render_last_window_to_buffer;

const WIDTH: u32 = 640;
const HEIGHT: u32 = 200;

#[test]
fn the_expanded_panel_is_taller_while_the_drag_hint_shows() {
    let island = island_in_bundled_font();
    island.set_expansion(1.0);
    let _ = render_last_window_to_buffer(WIDTH, HEIGHT);
    let without_hint = island.get_panel_height();

    island.set_drag_keys("Ctrl".into());
    island.set_drag_hint_shown(true);
    let _ = render_last_window_to_buffer(WIDTH, HEIGHT);
    let with_hint = island.get_panel_height();

    assert!(
        with_hint > without_hint,
        "panel height {with_hint:?} with the hint, {without_hint:?} without"
    );
}
