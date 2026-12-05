use crate::IslandWindow;
use crate::bridge::{CollapsedView, IslandOdometers};
use crate::test_platform::{island_in_bundled_font, render_last_window_to_buffer};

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
    }
}

fn notch_island(gap: f32) -> IslandWindow {
    let island = island_in_bundled_font();
    island.set_top_edge(true);
    island.set_notch_gap(gap);
    IslandOdometers::default().show_collapsed(&island, &collapsed_pill());
    island
}

#[test]
fn in_the_notch_the_camera_gap_stays_empty_and_the_top_edge_is_flat() {
    let island = notch_island(GAP);
    let buffer = render_last_window_to_buffer(WIDTH, HEIGHT);
    let stride = WIDTH as usize;
    let top = island.get_island_y().round() as usize;
    let bottom = (island.get_island_y() + island.get_collapsed_height()).round() as usize;
    let left = island.get_island_x().round() as usize;
    let centre = (island.get_island_x() + island.get_island_width() / 2.0).round() as usize;
    let ground = buffer[(bottom - 1) * stride + centre];
    assert_eq!(
        buffer[top * stride + left],
        ground,
        "the top left corner is rounded"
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
