use super::*;

fn bar_marker_rows_showing_fill(time_left: f64) -> usize {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    island.set_expansion(1.0);
    let view = expanded(
        Vec::new(),
        vec![limit_bar(
            LimitKind::FiveHour,
            96.0,
            time_left,
            "2026-11-25T09:05:00Z",
        )],
    );
    show_expanded(&island, &view);
    let buffer = magic_island_ui_kit::test_platform::render_last_window_to_buffer(640, 200);
    let fill =
        |pixel: &slint::Rgb8Pixel| pixel.r < 90 && pixel.g > 150 && pixel.g < 230 && pixel.b < 120;
    let rows: Vec<usize> = (0..200)
        .filter(|y| (0..640).filter(|x| fill(&buffer[y * 640 + x])).count() > 100)
        .collect();
    let (top, bottom) = (rows[0], rows[rows.len() - 1]);
    let dark = |pixel: &slint::Rgb8Pixel| pixel.r.max(pixel.g).max(pixel.b) < 40;
    let border = (1..639)
        .find(|x| {
            dark(&buffer[(top + 1) * 640 + x])
                && fill(&buffer[(top + 1) * 640 + x - 1])
                && dark(&buffer[(bottom - 1) * 640 + x])
        })
        .expect("the time marker's dark edge on the bar");
    (top + 1..bottom)
        .filter(|y| fill(&buffer[y * 640 + border]))
        .count()
}

#[derive(Debug, PartialEq)]
struct MarkerRuns {
    left_border: usize,
    core: usize,
    right_border: usize,
}

fn bar_marker_runs(island: &IslandWindow, scale: f32, time_left: f64) -> MarkerRuns {
    island
        .window()
        .dispatch_event(WindowEvent::ScaleFactorChanged {
            scale_factor: scale,
        });
    island.set_expansion(1.0);
    let view = expanded(
        Vec::new(),
        vec![limit_bar(
            LimitKind::FiveHour,
            96.0,
            time_left,
            "2026-11-25T09:05:00Z",
        )],
    );
    show_expanded(island, &view);
    let (width, height) = ((640.0 * scale) as usize, (200.0 * scale) as usize);
    let buffer = magic_island_ui_kit::test_platform::render_last_window_to_buffer(
        width as u32,
        height as u32,
    );
    let fill =
        |pixel: &slint::Rgb8Pixel| pixel.r < 90 && pixel.g > 150 && pixel.g < 230 && pixel.b < 120;
    let white = |pixel: &slint::Rgb8Pixel| pixel.r.min(pixel.g).min(pixel.b) > 230;
    let dark = |pixel: &slint::Rgb8Pixel| pixel.r.max(pixel.g).max(pixel.b) < 25;
    let top = (0..height)
        .find(|y| (0..width).filter(|x| fill(&buffer[y * width + x])).count() > 100)
        .expect("the green fill of the bar");
    let row = &buffer[(top + 1) * width..][..width];
    let first_white = (1..width)
        .find(|&x| white(&row[x]) && !fill(&row[x - 1]))
        .expect("the white core of the marker");
    let left_border = row[..first_white]
        .iter()
        .rev()
        .take_while(|pixel| dark(pixel))
        .count();
    let core = row[first_white..]
        .iter()
        .take_while(|pixel| white(pixel))
        .count();
    let right_border = row[first_white + core..]
        .iter()
        .take_while(|pixel| dark(pixel))
        .count();
    MarkerRuns {
        left_border,
        core,
        right_border,
    }
}

#[test]
fn the_bar_marker_runs_the_full_height_of_the_bar_even_under_the_text() {
    for (time_left, place) in [
        (92.0, "under the '96% left' text"),
        (50.0, "away from the text"),
        (9.0, "under the '5h' label"),
    ] {
        assert_eq!(
            bar_marker_rows_showing_fill(time_left),
            0,
            "the marker {place} must cover the fill from top to bottom"
        );
    }
}

#[test]
fn the_bar_label_has_a_dark_outline_against_the_fill() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    island.set_expansion(1.0);
    let view = expanded(
        Vec::new(),
        vec![limit_bar(
            LimitKind::FiveHour,
            96.0,
            50.0,
            "2026-11-25T09:05:00Z",
        )],
    );
    show_expanded(&island, &view);
    let buffer = magic_island_ui_kit::test_platform::render_last_window_to_buffer(640, 200);
    let fill =
        |pixel: &slint::Rgb8Pixel| pixel.r < 90 && pixel.g > 150 && pixel.g < 230 && pixel.b < 120;
    let white = |pixel: &slint::Rgb8Pixel| pixel.r.min(pixel.g).min(pixel.b) > 230;
    let rows: Vec<usize> = (0..200)
        .filter(|y| (0..640).filter(|x| fill(&buffer[y * 640 + x])).count() > 100)
        .collect();
    let row = &buffer[((rows[0] + rows[rows.len() - 1]) / 2) * 640..][..640];
    let bar_left = (0..640)
        .find(|&x| fill(&row[x]))
        .expect("the fill in the middle row");
    let glyph_left = (bar_left..640)
        .find(|&x| white(&row[x]))
        .expect("the 'C' of the label");
    let darkest_left_of_glyph = row[glyph_left - 2..glyph_left]
        .iter()
        .map(|pixel| pixel.r.max(pixel.g).max(pixel.b))
        .min()
        .expect("two pixels left of the glyph");
    assert!(
        darkest_left_of_glyph < 110,
        "the label edge meets the fill without a dark outline: the darkest pixel beside it peaks at {darkest_left_of_glyph}"
    );
}

#[test]
fn the_island_week_bar_paints_a_custom_over_pace_colour_in_its_deep_shade() {
    use magic_island_settings::{DEFAULT_LIMIT_COLORS, LimitColors, RingStyle, limit_palette};
    use magic_island_shared::color::Rgb;
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let custom = LimitColors {
        over_pace: Rgb::from_hex("#0A84FF").expect("a valid hex"),
        ..DEFAULT_LIMIT_COLORS
    };
    crate::ring_palette::apply(&island, &limit_palette(RingStyle::Custom, Some(&custom)));
    island.set_expansion(1.0);
    let view = expanded(
        Vec::new(),
        vec![limit_bar(
            LimitKind::SevenDay,
            40.0,
            90.0,
            "2026-11-29T09:05:00Z",
        )],
    );
    show_expanded(&island, &view);
    let buffer = magic_island_ui_kit::test_platform::render_last_window_to_buffer(640, 200);
    let deep_blue = buffer
        .iter()
        .filter(|pixel| {
            pixel.r.abs_diff(0x07) <= 8
                && pixel.g.abs_diff(0x5A) <= 8
                && pixel.b.abs_diff(0xAD) <= 8
        })
        .count();
    assert!(
        deep_blue > 100,
        "the over-pace week bar is not the custom blue in its deep shade: {deep_blue} pixels"
    );
}

#[test]
fn the_bar_marker_has_a_one_pixel_border_on_both_sides_at_every_scale() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    for (scale, time_left, core) in [
        (1.0, 3.0, 2),
        (1.25, 81.0, 3),
        (1.5, 30.0, 3),
        (1.5, 3.0, 3),
        (1.75, 81.0, 4),
        (2.0, 30.0, 4),
        (2.0, 3.0, 4),
    ] {
        assert_eq!(
            bar_marker_runs(&island, scale, time_left),
            MarkerRuns {
                left_border: 1,
                core,
                right_border: 1,
            },
            "the marker at {time_left} % on a {scale}x display"
        );
    }
}
