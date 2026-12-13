use std::cell::Cell;
use std::rc::Rc;

use crate::bridge::{CollapsedView, IslandOdometers};
use crate::test_platform::island_in_bundled_font;
use magic_island_ui_kit::test_platform::render_last_window_to_buffer;

const WIDTH: u32 = 640;
const HEIGHT: u32 = 200;
const CAMERA_GAP_PX: f32 = 202.0;

fn pill(amount: &str, speed: &str) -> CollapsedView {
    CollapsedView {
        running: true,
        amount: amount.to_string(),
        speed: speed.to_string(),
        count: 12,
        providers: vec!["claude".into(), "codex".into()],
        ring_visible: true,
        has_inner: false,
        outer_ring: None,
        inner_ring: None,
        ..Default::default()
    }
}

#[test]
fn the_expanded_size_callback_fires_when_only_the_width_grows() {
    let island = island_in_bundled_font();
    island.set_top_edge(true);
    island.set_notch_gap(CAMERA_GAP_PX);
    island.set_expansion(1.0);
    let odometers = IslandOdometers::default();
    odometers.show_collapsed(&island, &pill("$7.74", "140 t/s"));
    island.set_running_presence(1.0);
    island.set_speed_presence(0.0);
    let _ = render_last_window_to_buffer(WIDTH, HEIGHT);
    let width_before = island.get_expanded_width();
    let height_before = island.get_expanded_height();

    let callbacks = Rc::new(Cell::new(0_u32));
    let counter = callbacks.clone();
    island.on_expanded_size_changed(move || counter.set(counter.get() + 1));
    odometers.show_collapsed(&island, &pill("$1,217.74", "140 t/s"));
    island.set_speed_presence(1.0);
    let _ = render_last_window_to_buffer(WIDTH, HEIGHT);

    assert!(island.get_expanded_width() > width_before);
    assert_eq!(island.get_expanded_height(), height_before);
    assert!(
        callbacks.get() > 0,
        "the expanded size callback did not fire for a width-only change"
    );
}

#[test]
fn a_share_column_widens_only_the_expanded_island_by_its_width_and_one_spacing() {
    let island = island_in_bundled_font();
    let _ = render_last_window_to_buffer(WIDTH, HEIGHT);
    let expanded_before = island.get_expanded_width();
    let collapsed_before = island.get_island_width();
    island.set_rows_share_column(true);
    let _ = render_last_window_to_buffer(WIDTH, HEIGHT);
    let widened = island.get_expanded_width() - expanded_before;
    assert!(widened > 8.0, "the share column added only {widened}px");
    assert_eq!(island.get_island_width(), collapsed_before);
    island.set_rows_share_column(false);
    let _ = render_last_window_to_buffer(WIDTH, HEIGHT);
    assert_eq!(island.get_expanded_width(), expanded_before);
}
