use slint::platform::software_renderer::PremultipliedRgbaColor;

use crate::IslandWindow;
use crate::bridge::{CollapsedView, IslandOdometers};
use crate::test_platform::island_in_bundled_font;
use magic_island_ui_kit::offscreen::{last_window, redraw_into};

const WIDTH: u32 = 640;
const HEIGHT: u32 = 200;
const GAP: f32 = 120.0;

fn collapsed_pill() -> CollapsedView {
    CollapsedView {
        running: true,
        amount: "8888".to_string(),
        speed: String::new(),
        count: 2,
        providers: Vec::new(),
        ring_visible: true,
        has_inner: false,
        outer_ring: None,
        inner_ring: None,
        ..Default::default()
    }
}

fn notch_island(gap: f32) -> IslandWindow {
    let island = island_in_bundled_font();
    island.set_top_edge(true);
    island.set_notch_gap(gap);
    IslandOdometers::default().show_collapsed(&island, &collapsed_pill());
    island
}

fn render_rgba() -> Vec<[u8; 4]> {
    let mut buffer = vec![PremultipliedRgbaColor::default(); (WIDTH * HEIGHT) as usize];
    redraw_into(&last_window().unwrap(), &mut buffer, WIDTH, HEIGHT);
    buffer
        .iter()
        .map(|pixel| [pixel.red, pixel.green, pixel.blue, pixel.alpha])
        .collect()
}

#[test]
fn in_the_notch_the_camera_gap_stays_empty_and_the_top_edge_is_flat() {
    let island = notch_island(GAP);
    let buffer = render_rgba();
    let stride = WIDTH as usize;
    let top = island.get_island_y().round() as usize;
    let bottom = (island.get_island_y() + island.get_collapsed_height()).round() as usize;
    let left = island.get_island_x().round() as usize;
    let right = (island.get_island_x() + island.get_island_width()).round() as usize - 1;
    let centre = (island.get_island_x() + island.get_island_width() / 2.0).round() as usize;
    let ground = buffer[(bottom - 1) * stride + centre];
    assert_eq!(
        buffer[top * stride + left],
        ground,
        "the top left corner is rounded"
    );
    assert_eq!(
        buffer[top * stride + right],
        ground,
        "the top right corner is rounded"
    );
    let gap_left = centre - (GAP / 2.0) as usize;
    let gap_right = centre + (GAP / 2.0) as usize;
    for y in top..bottom {
        for x in gap_left..gap_right {
            assert_eq!(
                buffer[y * stride + x],
                ground,
                "content inside the camera gap at ({x}, {y})"
            );
        }
    }
}
