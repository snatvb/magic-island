use super::*;
use slint::ComponentHandle;

fn rest_pixels_in(family: &str) -> Vec<slint::Rgb8Pixel> {
    let island = crate::test_platform::island_in_bundled_font();
    island.global::<crate::AppFont>().set_family(family.into());
    show_settled(&island, &running_view_showing("240 t/s"));
    magic_island_ui_kit::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H)
}

#[test]
fn the_bundled_font_draws_other_pixels_than_a_missing_family() {
    let bundled = rest_pixels_in(magic_island_ui_kit::test_platform::BUNDLED_FAMILY);
    let missing = rest_pixels_in("No Such Family");
    assert!(
        bundled != missing,
        "the island drew the same pixels in the bundled font as in a missing family"
    );
}
