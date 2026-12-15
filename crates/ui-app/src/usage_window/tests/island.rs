use super::*;
fn expanded_island() -> IslandWindow {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    island.set_expansion(1.0);
    let view = bridge::expanded_view(
        &plain_snapshot(),
        clock(),
        ShareRings::Off,
        SharePeriod::Today,
        false,
    );
    bridge::IslandOdometers::default().show_expanded(&island, &view);
    island
}

#[test]
fn the_island_footer_shows_a_blue_details_link() {
    let _island = expanded_island();
    let buffer = magic_island_ui_kit::test_platform::render_last_window_to_buffer(640, 200);
    let blue = |x: usize, y: usize| {
        let pixel = &buffer[y * 640 + x];
        pixel.b > 150
            && pixel.b.saturating_sub(pixel.r) > 90
            && pixel.b.saturating_sub(pixel.g) > 50
    };
    let count = (40..200)
        .flat_map(|y| (300..520).map(move |x| (x, y)))
        .filter(|(x, y)| blue(*x, *y))
        .count();
    assert!(
        count >= 40,
        "the footer shows no blue 'Details ›' link ({count} blue pixels)"
    );
}
