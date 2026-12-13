use crate::IslandWindow;
use crate::bridge::{CollapsedView, IslandOdometers};
use crate::test_platform::island_in_bundled_font;
use magic_island_ui_kit::test_platform::render_last_window_to_buffer;
use slint::ComponentHandle;
use slint::platform::WindowEvent;

const WIDTH: u32 = 640;
const HEIGHT: u32 = 200;
const DIGITS: &str = "8888";
const DIGIT_COUNT: f32 = 4.0;
const CENTRE_TOLERANCE_PHYSICAL_PX: f32 = 0.5;

fn pill(amount: &str) -> CollapsedView {
    CollapsedView {
        running: false,
        amount: amount.to_string(),
        speed: String::new(),
        count: 0,
        providers: Vec::new(),
        ring_visible: true,
        has_inner: false,
        outer_ring: None,
        inner_ring: None,
        ..Default::default()
    }
}

fn pill_at_scale(scale: f32) -> IslandWindow {
    let island = island_in_bundled_font();
    island
        .window()
        .dispatch_event(WindowEvent::ScaleFactorChanged {
            scale_factor: scale,
        });
    IslandOdometers::default().show_collapsed(&island, &pill(DIGITS));
    render(scale);
    island
}

fn render(scale: f32) -> Vec<slint::Rgb8Pixel> {
    render_last_window_to_buffer(physical(WIDTH, scale), physical(HEIGHT, scale))
}

fn physical(logical: u32, scale: f32) -> u32 {
    (logical as f32 * scale).round() as u32
}

fn luminance(pixel: slint::Rgb8Pixel) -> i32 {
    pixel.r as i32 + pixel.g as i32 + pixel.b as i32
}

struct InkRows {
    first: usize,
    last: usize,
}

fn digit_ink_rows(island: &IslandWindow, scale: f32) -> InkRows {
    let buffer = render(scale);
    let stride = physical(WIDTH, scale) as usize;
    let pill_centre = (island.get_island_y() + island.get_collapsed_height() / 2.0) * scale;
    let background = luminance(buffer[pill_centre.round() as usize * stride + stride / 4]);
    let left = (island.get_amount_x() * scale).floor() as usize;
    let right = ((island.get_amount_x() + island.get_amount_digit_width() * DIGIT_COUNT) * scale)
        .ceil() as usize;
    let top = ((island.get_amount_y() - 4.0) * scale).floor().max(0.0) as usize;
    let bottom =
        ((island.get_amount_y() + island.get_amount_digit_height() + 4.0) * scale).ceil() as usize;
    let mut contrast = Vec::new();
    for y in top..bottom {
        for x in left..right {
            let diff = (luminance(buffer[y * stride + x]) - background).abs();
            contrast.push((y, diff));
        }
    }
    let strongest = contrast.iter().map(|&(_, diff)| diff).max().unwrap_or(0);
    let inked: Vec<usize> = contrast
        .iter()
        .filter(|&&(_, diff)| diff * 2 >= strongest && strongest > 0)
        .map(|&(y, _)| y)
        .collect();
    InkRows {
        first: *inked.iter().min().expect("the digits paint nothing"),
        last: *inked.iter().max().expect("the digits paint nothing"),
    }
}

fn assert_digits_centred_on_pill(scale: f32) {
    let island = pill_at_scale(scale);
    let rows = digit_ink_rows(&island, scale);
    let ink_centre = (rows.first + rows.last + 1) as f32 / 2.0;
    let pill_centre = (island.get_island_y() + island.get_collapsed_height() / 2.0) * scale;
    let off_by = ink_centre - pill_centre;
    assert!(
        off_by.abs() <= CENTRE_TOLERANCE_PHYSICAL_PX,
        "at scale {scale} the digit ink runs rows {}..={} (centre {ink_centre}) while the pill \
         centre is {pill_centre} physical px: off by {off_by}",
        rows.first,
        rows.last
    );
}

#[test]
fn the_collapsed_digits_sit_on_the_pill_centre_at_scale_one() {
    assert_digits_centred_on_pill(1.0);
}

#[test]
fn the_collapsed_digits_sit_on_the_pill_centre_at_scale_two() {
    assert_digits_centred_on_pill(2.0);
}
