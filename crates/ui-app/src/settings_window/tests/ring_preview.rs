use super::rings::{ALMOST_OUT, LITTLE_LEFT, ON_PACE, OVER_PACE, Rig, color, rgb, rig};
use super::*;
use magic_island_shared::color::Rgb;
use slint::Color;

const PAGE_WIDTH: u32 = 880;
const PAGE_HEIGHT: u32 = 1100;
const SWATCH_TOLERANCE: u8 = 3;
const LIMIT_COLOURS_TOP_ROW: usize = 712;

fn appearance_page_with_blue_swatch(name: &str) -> Rig {
    let rig = rig(name, "");
    state(&rig.window).invoke_ring_style_chosen(2);
    rig.window.set_page(Page::Appearance);
    state(&rig.window).set_limit_on_pace(Color::from_rgb_u8(0, 0, 255));
    magic_island_ui_kit::test_platform::finish_animations();
    rig
}

fn page_pixel(x: f32, y: f32) -> u8 {
    let buffer =
        magic_island_ui_kit::test_platform::render_last_window_to_buffer(PAGE_WIDTH, PAGE_HEIGHT);
    buffer[(y as usize) * PAGE_WIDTH as usize + (x as usize)].b
}

fn blue_swatch_centre() -> (f32, f32) {
    let buffer =
        magic_island_ui_kit::test_platform::render_last_window_to_buffer(PAGE_WIDTH, PAGE_HEIGHT);
    let mut sum_x = 0usize;
    let mut sum_y = 0usize;
    let mut count = 0usize;
    for (index, pixel) in buffer.iter().enumerate() {
        if pixel.r < 6 && pixel.g < 6 && pixel.b > 250 {
            sum_x += index % PAGE_WIDTH as usize;
            sum_y += index / PAGE_WIDTH as usize;
            count += 1;
        }
    }
    assert!(
        count > 200,
        "the pure blue ring swatch is not drawn ({count} pixels)"
    );
    (sum_x as f32 / count as f32, sum_y as f32 / count as f32)
}

fn assert_swatch_channel(actual: u8, expected: f32) {
    let expected = expected.round() as u8;
    assert!(
        actual.abs_diff(expected) <= SWATCH_TOLERANCE,
        "{actual} vs {expected}"
    );
}

fn hover_swatch(rig: &Rig, (x, y): (f32, f32)) {
    rig.window
        .window()
        .dispatch_event(WindowEvent::PointerMoved {
            position: slint::LogicalPosition::new(x, y),
        });
    magic_island_ui_kit::test_platform::finish_animations();
}

#[test]
fn the_ring_swatch_fades_on_hover_and_press() {
    let rig = appearance_page_with_blue_swatch("rings-swatch-fade");
    let centre = blue_swatch_centre();
    let rest = page_pixel(centre.0, centre.1);
    assert_eq!(rest, 255);
    let card = page_pixel(centre.0, centre.1 - 16.0);
    assert!(
        card < 250,
        "the sample point above the swatch is not the card"
    );

    hover_swatch(&rig, centre);
    assert_swatch_channel(
        page_pixel(centre.0, centre.1),
        rest as f32 * 0.8 + card as f32 * 0.2,
    );

    rig.window
        .window()
        .dispatch_event(WindowEvent::PointerPressed {
            position: slint::LogicalPosition::new(centre.0, centre.1),
            button: PointerEventButton::Left,
        });
    magic_island_ui_kit::test_platform::finish_animations();
    assert_swatch_channel(
        page_pixel(centre.0, centre.1),
        rest as f32 * 0.6 + card as f32 * 0.4,
    );

    rig.window
        .window()
        .dispatch_event(WindowEvent::PointerReleased {
            position: slint::LogicalPosition::new(centre.0, centre.1),
            button: PointerEventButton::Left,
        });
    rig.window
        .window()
        .dispatch_event(WindowEvent::PointerExited);
}

use crate::RingPalette;

const ON_PACE_SHADE: &str = "#218E3C";
const LITTLE_LEFT_SHADE: &str = "#AD9207";
const OVER_PACE_SHADE: &str = "#AD6C07";
const ALMOST_OUT_SHADE: &str = "#AD2F27";
const BLUE: &str = "#0A84FF";
const BLUE_SHADE: &str = "#075AAD";
const PIXEL_TOLERANCE: u8 = 8;
const CARD: &str = "#1C1C1E";

fn near(pixel: &slint::Rgb8Pixel, want: Rgb) -> bool {
    pixel.r.abs_diff(want.red) <= PIXEL_TOLERANCE
        && pixel.g.abs_diff(want.green) <= PIXEL_TOLERANCE
        && pixel.b.abs_diff(want.blue) <= PIXEL_TOLERANCE
}

fn count_near(buffer: &[slint::Rgb8Pixel], hex: &str) -> usize {
    let want = rgb(hex);
    buffer.iter().filter(|pixel| near(pixel, want)).count()
}

fn count_near_from_row(buffer: &[slint::Rgb8Pixel], hex: &str, top_row: usize) -> usize {
    let want = rgb(hex);
    buffer
        .iter()
        .enumerate()
        .filter(|(index, pixel)| index / PAGE_WIDTH as usize >= top_row && near(pixel, want))
        .count()
}

fn count_near_left(buffer: &[slint::Rgb8Pixel], hex: &str, limit_x: usize) -> usize {
    let want = rgb(hex);
    buffer
        .iter()
        .enumerate()
        .filter(|(index, pixel)| index % PAGE_WIDTH as usize <= limit_x && near(pixel, want))
        .count()
}

fn pixel_at(buffer: &[slint::Rgb8Pixel], (x, y): (usize, usize)) -> slint::Rgb8Pixel {
    buffer[y * PAGE_WIDTH as usize + x]
}

fn show_appearance(rig: &Rig) {
    rig.window.set_page(Page::Appearance);
    magic_island_ui_kit::test_platform::finish_animations();
}

fn render_appearance(rig: &Rig) -> Vec<slint::Rgb8Pixel> {
    state(&rig.window).set_status("".into());
    magic_island_ui_kit::test_platform::finish_animations();
    magic_island_ui_kit::test_platform::render_last_window_to_buffer(PAGE_WIDTH, PAGE_HEIGHT)
}

fn solid_bbox(
    buffer: &[slint::Rgb8Pixel],
    hex: &str,
    min_run: usize,
) -> (usize, usize, usize, usize) {
    let want = rgb(hex);
    let width = PAGE_WIDTH as usize;
    let height = PAGE_HEIGHT as usize;
    let mut found: Option<(usize, usize, usize, usize)> = None;
    for x in 0..width {
        for y in 0..height {
            if !near(&buffer[y * width + x], want) {
                continue;
            }
            let mut run = 0;
            while y + run < height && near(&buffer[(y + run) * width + x], want) {
                run += 1;
            }
            if run < min_run {
                continue;
            }
            let (x_min, x_max, y_min, y_max) = found.get_or_insert((x, x, y, y + run - 1));
            *x_min = (*x_min).min(x);
            *x_max = (*x_max).max(x);
            *y_min = (*y_min).min(y);
            *y_max = (*y_max).max(y + run - 1);
        }
    }
    found.expect("no solid blob of the colour")
}

#[test]
fn the_default_preview_paints_each_ink_and_its_deep_shade() {
    let rig = rig("preview-default-inks", "");
    show_appearance(&rig);
    let buffer = render_appearance(&rig);
    for hex in [
        ON_PACE,
        LITTLE_LEFT,
        OVER_PACE,
        ALMOST_OUT,
        ON_PACE_SHADE,
        LITTLE_LEFT_SHADE,
        OVER_PACE_SHADE,
        ALMOST_OUT_SHADE,
    ] {
        assert!(count_near(&buffer, hex) >= 20, "{hex} is not painted");
    }
}

#[test]
fn editing_little_left_recolours_the_preview_without_reopening_the_page() {
    let rig = rig("preview-live-edit", "");
    state(&rig.window).invoke_ring_style_chosen(2);
    show_appearance(&rig);

    state(&rig.window).invoke_ring_edited(1, color(BLUE));

    let buffer = render_appearance(&rig);
    assert!(
        count_near_left(&buffer, BLUE, 440) >= 20,
        "the edited ink is not painted on the left half"
    );
    assert!(
        count_near_left(&buffer, BLUE_SHADE, 440) >= 20,
        "the edited shade is not painted on the left half"
    );
    assert_eq!(
        count_near(&buffer, LITTLE_LEFT),
        0,
        "the old ink is still painted"
    );
}

#[test]
fn the_calm_preview_drops_green_and_orange_but_keeps_red() {
    let rig = rig("preview-calm", "");
    state(&rig.window).invoke_ring_style_chosen(1);
    show_appearance(&rig);
    let palette = rig.window.global::<RingPalette>();
    assert_eq!(palette.get_mark(), color("#FFFFFF"));
    assert_eq!(palette.get_track(), color("#2C2C2E"));

    let buffer = render_appearance(&rig);
    assert_eq!(
        count_near_from_row(&buffer, ON_PACE, LIMIT_COLOURS_TOP_ROW),
        0,
        "green survived in calm"
    );
    assert_eq!(count_near(&buffer, OVER_PACE), 0, "orange survived in calm");
    assert!(
        count_near(&buffer, ALMOST_OUT) >= 20,
        "almost-out red is missing from calm"
    );
}

#[test]
fn the_over_pace_swatch_pill_shows_the_colour_and_its_deep_shade() {
    let rig = rig("preview-pill-over-pace", "");
    state(&rig.window).invoke_ring_style_chosen(2);
    show_appearance(&rig);
    let buffer = render_appearance(&rig);
    let (x_min, x_max, y_min, y_max) = solid_bbox(&buffer, OVER_PACE, 18);
    let centre_y = (y_min + y_max) / 2;
    assert!(
        near(
            &pixel_at(&buffer, ((x_min + x_max) / 2, centre_y)),
            rgb(OVER_PACE)
        ),
        "the left half of the pill is not the colour"
    );
    assert!(
        near(
            &pixel_at(&buffer, (x_max + 9, centre_y)),
            rgb(OVER_PACE_SHADE)
        ),
        "the right half of the pill is not the deep shade"
    );
}

fn preview_bar_widths(buffer: &[slint::Rgb8Pixel], y: usize) -> Vec<usize> {
    let row = &buffer[y * PAGE_WIDTH as usize..(y + 1) * PAGE_WIDTH as usize];
    let card_rgb = rgb(CARD);
    let card = |pixel: &slint::Rgb8Pixel| near(pixel, card_rgb);
    let (Some(first), Some(last)) = (row.iter().position(card), row.iter().rposition(card)) else {
        return Vec::new();
    };
    row[first..=last]
        .split(card)
        .map(<[slint::Rgb8Pixel]>::len)
        .filter(|&width| width > 50)
        .collect()
}

fn is_preview_bar_row(buffer: &[slint::Rgb8Pixel], y: usize) -> bool {
    let widths = preview_bar_widths(buffer, y);
    widths.len() == 4 && widths.iter().all(|&width| width > 100)
}

#[test]
fn the_four_preview_columns_share_the_card_width_equally() {
    let rig = rig("preview-equal-columns", "");
    show_appearance(&rig);
    let buffer = render_appearance(&rig);
    let first_bar_row = (LIMIT_COLOURS_TOP_ROW..PAGE_HEIGHT as usize)
        .find(|&y| is_preview_bar_row(&buffer, y))
        .expect("a row crossing the four preview bars");
    let widths = preview_bar_widths(&buffer, first_bar_row + 2);
    let spread = widths.iter().max().unwrap() - widths.iter().min().unwrap();
    assert!(spread <= 2, "the preview bars differ in width: {widths:?}");
}
