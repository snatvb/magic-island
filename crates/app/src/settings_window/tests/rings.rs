use super::*;
use crate::LimitInk;
use magic_island_core::color::Rgb;
use magic_island_core::settings::{DEFAULT_LIMIT_COLORS, LimitColors};
use slint::Color;

const ON_PACE: &str = "#30D158";
const LITTLE_LEFT: &str = "#FFD60A";
const OVER_PACE: &str = "#FF9F0A";
pub(super) const ALMOST_OUT: &str = "#FF453A";
const CALM_GREY: &str = "#98989F";

pub(super) struct Rig {
    pub(super) island: IslandWindow,
    pub(super) window: AppWindow,
    pub(super) path: PathBuf,
    _scratch: Scratch,
}

pub(super) fn rig(name: &str, file_text: &str) -> Rig {
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let scratch = Scratch::new(name);
    let path = scratch.file(file_text);
    let loaded = config::load_settings(Some(&path));
    let (events, _received) = mpsc::channel();
    let panel = SettingsPanel::new(
        island.as_weak(),
        Rc::new(Cell::new(None)),
        Rc::new(RefCell::new(loaded.settings)),
        Some(path.clone()),
        events,
        Arc::new(Mutex::new(Some(snapshot_with(&[])))),
        ShareRingsHandle {
            switches: bridge::DisplaySwitches::new(SpeedWindowSwitches::default()),
            clock: fixed_clock(),
            odometers: Rc::new(bridge::IslandOdometers::default()),
        },
    );
    let window = AppWindow::new().expect("settings window on the software platform");
    panel.attach(&window);
    Rig {
        island,
        window,
        path,
        _scratch: scratch,
    }
}

fn ink(global: LimitInk<'_>) -> [Color; 4] {
    [
        global.get_on_pace(),
        global.get_little_left(),
        global.get_over_pace(),
        global.get_almost_out(),
    ]
}

fn island_ink(island: &IslandWindow) -> [Color; 4] {
    ink(island.global::<LimitInk>())
}

fn app_ink(window: &AppWindow) -> [Color; 4] {
    ink(window.global::<LimitInk>())
}

pub(super) fn color(hex: &str) -> Color {
    let rgb = Rgb::from_hex(hex).expect("a valid hex color");
    Color::from_rgb_u8(rgb.red, rgb.green, rgb.blue)
}

pub(super) fn rgb(hex: &str) -> Rgb {
    Rgb::from_hex(hex).expect("a valid hex color")
}

fn the_default_ink() -> [Color; 4] {
    [
        color(ON_PACE),
        color(LITTLE_LEFT),
        color(OVER_PACE),
        color(ALMOST_OUT),
    ]
}

fn ink_with(slot: usize, hex: &str) -> [Color; 4] {
    let mut expected = the_default_ink();
    expected[slot] = color(hex);
    expected
}

fn limit_colors_with(slot: usize, hex: &str) -> LimitColors {
    let mut colors = DEFAULT_LIMIT_COLORS;
    match slot {
        0 => colors.on_pace = rgb(hex),
        1 => colors.little_left = rgb(hex),
        2 => colors.over_pace = rgb(hex),
        _ => colors.almost_out = rgb(hex),
    }
    colors
}

pub(super) fn saved(rig: &Rig) -> Settings {
    Settings::from_toml(&std::fs::read_to_string(&rig.path).unwrap()).unwrap()
}

#[test]
fn editing_little_left_repaints_both_windows_and_saves_only_that_color() {
    let rig = rig("rings-little-left", "");
    state(&rig.window).invoke_ring_style_chosen(2);
    let expected = ink_with(1, "#123456");

    state(&rig.window).invoke_ring_edited(1, color("#123456"));

    assert_eq!(island_ink(&rig.island), expected);
    assert_eq!(app_ink(&rig.window), expected);
    let text = std::fs::read_to_string(&rig.path).unwrap();
    assert!(text.contains("little_left = \"#123456\""), "{text}");
    assert_eq!(
        saved(&rig).limit_colors,
        Some(limit_colors_with(1, "#123456"))
    );
}

#[test]
fn an_index_outside_the_five_slots_changes_nothing() {
    let rig = rig("rings-index-outside", "");
    state(&rig.window).invoke_ring_style_chosen(2);
    let ink_before = island_ink(&rig.island);
    let saved_before = std::fs::read_to_string(&rig.path).unwrap();

    for index in [-1, 5, 99] {
        state(&rig.window).invoke_ring_edited(index, color("#123456"));
        state(&rig.window).invoke_ring_hex_entered(index, "#123456".into());
        assert_eq!(island_ink(&rig.island), ink_before, "index {index}");
        assert_eq!(
            std::fs::read_to_string(&rig.path).unwrap(),
            saved_before,
            "index {index}"
        );
    }
}

#[test]
fn every_slot_edits_its_own_risk_color_in_both_windows() {
    for (slot, hex) in [
        (0, "#112233"),
        (1, "#223344"),
        (2, "#334455"),
        (3, "#445566"),
    ] {
        let rig = rig(&format!("rings-slot-{slot}"), "");
        state(&rig.window).invoke_ring_style_chosen(2);

        state(&rig.window).invoke_ring_edited(slot, color(hex));

        let expected = ink_with(slot as usize, hex);
        assert_eq!(island_ink(&rig.island), expected, "slot {slot}");
        assert_eq!(app_ink(&rig.window), expected, "slot {slot}");
        assert_eq!(
            saved(&rig).limit_colors,
            Some(limit_colors_with(slot as usize, hex)),
            "slot {slot}",
        );
    }
}

#[test]
fn choosing_calm_greys_the_risk_colors_and_default_brings_them_back() {
    let rig = rig("rings-calm", "");

    state(&rig.window).invoke_ring_style_chosen(1);

    let mut grey = [color(CALM_GREY); 4];
    grey[3] = color(ALMOST_OUT);
    assert_eq!(island_ink(&rig.island), grey);
    assert_eq!(app_ink(&rig.window), grey);
    let text = std::fs::read_to_string(&rig.path).unwrap();
    assert!(text.contains("ring_style = \"calm\""), "{text}");

    state(&rig.window).invoke_ring_style_chosen(0);

    assert_eq!(island_ink(&rig.island), the_default_ink());
    assert_eq!(app_ink(&rig.window), the_default_ink());
}

#[test]
fn choosing_custom_without_stored_colors_stores_the_default_risk_colors() {
    let rig = rig("rings-custom-start", "");

    state(&rig.window).invoke_ring_style_chosen(2);

    assert_eq!(saved(&rig).limit_colors, Some(DEFAULT_LIMIT_COLORS));
    assert_eq!(island_ink(&rig.island), the_default_ink());
    assert_eq!(app_ink(&rig.window), the_default_ink());
}

#[test]
fn a_valid_hex_entry_is_an_edit_and_an_invalid_one_keeps_the_colors() {
    let rig = rig("rings-hex", "");
    state(&rig.window).invoke_ring_style_chosen(2);
    let ink_before = island_ink(&rig.island);
    let saved_before = std::fs::read_to_string(&rig.path).unwrap();

    state(&rig.window).invoke_ring_hex_entered(0, "#30D15".into());
    assert_eq!(island_ink(&rig.island), ink_before);
    assert_eq!(std::fs::read_to_string(&rig.path).unwrap(), saved_before);

    state(&rig.window).invoke_ring_hex_entered(2, "#112233".into());
    assert_eq!(island_ink(&rig.island), ink_with(2, "#112233"));
    assert_eq!(app_ink(&rig.window), ink_with(2, "#112233"));
}

#[test]
fn switching_custom_to_default_and_back_restores_the_stored_colors() {
    let rig = rig("rings-switch", "");
    state(&rig.window).invoke_ring_style_chosen(2);
    state(&rig.window).invoke_ring_edited(0, color("#0A84FF"));

    state(&rig.window).invoke_ring_style_chosen(0);
    assert_eq!(island_ink(&rig.island), the_default_ink());
    assert_eq!(app_ink(&rig.window), the_default_ink());
    assert!(saved(&rig).limit_colors.is_some());

    state(&rig.window).invoke_ring_style_chosen(2);
    assert_eq!(island_ink(&rig.island), ink_with(0, "#0A84FF"));
    assert_eq!(app_ink(&rig.window), ink_with(0, "#0A84FF"));
}

#[test]
fn a_file_that_stores_the_risk_colors_shows_them_and_paints_both_windows() {
    let rig = rig(
        "rings-stored",
        "ring_style = \"custom\"\n\n[limit_colors]\non_pace = \"#0A84FF\"\n",
    );

    assert_eq!(
        saved(&rig).limit_colors,
        Some(limit_colors_with(0, "#0A84FF"))
    );
    assert_eq!(app_ink(&rig.window), ink_with(0, "#0A84FF"));
    assert_eq!(state(&rig.window).get_limit_on_pace(), color("#0A84FF"));
    assert_eq!(
        state(&rig.window).get_limit_on_pace_hex().as_str(),
        "#0A84FF"
    );

    state(&rig.window).invoke_ring_style_chosen(2);

    assert_eq!(island_ink(&rig.island), ink_with(0, "#0A84FF"));
}

const PAGE_WIDTH: u32 = 880;
const PAGE_HEIGHT: u32 = 750;
const SWATCH_TOLERANCE: u8 = 3;

fn appearance_page_with_blue_swatch(name: &str) -> Rig {
    let rig = rig(name, "");
    state(&rig.window).invoke_ring_style_chosen(2);
    rig.window.set_page(Page::Appearance);
    state(&rig.window).set_limit_on_pace(Color::from_rgb_u8(0, 0, 255));
    crate::test_platform::finish_animations();
    rig
}

fn page_pixel(x: f32, y: f32) -> u8 {
    let buffer = crate::test_platform::render_last_window_to_buffer(PAGE_WIDTH, PAGE_HEIGHT);
    buffer[(y as usize) * PAGE_WIDTH as usize + (x as usize)].b
}

fn blue_swatch_centre() -> (f32, f32) {
    let buffer = crate::test_platform::render_last_window_to_buffer(PAGE_WIDTH, PAGE_HEIGHT);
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
    crate::test_platform::finish_animations();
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
    crate::test_platform::finish_animations();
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

fn near(pixel: &slint::Rgb8Pixel, hex: &str) -> bool {
    let want = rgb(hex);
    pixel.r.abs_diff(want.red) <= PIXEL_TOLERANCE
        && pixel.g.abs_diff(want.green) <= PIXEL_TOLERANCE
        && pixel.b.abs_diff(want.blue) <= PIXEL_TOLERANCE
}

fn count_near(buffer: &[slint::Rgb8Pixel], hex: &str) -> usize {
    buffer.iter().filter(|pixel| near(pixel, hex)).count()
}

fn count_near_left(buffer: &[slint::Rgb8Pixel], hex: &str, limit_x: usize) -> usize {
    buffer
        .iter()
        .enumerate()
        .filter(|(index, pixel)| index % PAGE_WIDTH as usize <= limit_x && near(pixel, hex))
        .count()
}

fn pixel_at(buffer: &[slint::Rgb8Pixel], (x, y): (usize, usize)) -> slint::Rgb8Pixel {
    buffer[y * PAGE_WIDTH as usize + x]
}

fn show_appearance(rig: &Rig) {
    rig.window.set_page(Page::Appearance);
    crate::test_platform::finish_animations();
}

fn render_appearance(rig: &Rig) -> Vec<slint::Rgb8Pixel> {
    state(&rig.window).set_status("".into());
    crate::test_platform::finish_animations();
    crate::test_platform::render_last_window_to_buffer(PAGE_WIDTH, PAGE_HEIGHT)
}

fn solid_bbox(
    buffer: &[slint::Rgb8Pixel],
    hex: &str,
    min_run: usize,
) -> (usize, usize, usize, usize) {
    let width = PAGE_WIDTH as usize;
    let height = PAGE_HEIGHT as usize;
    let mut found: Option<(usize, usize, usize, usize)> = None;
    for x in 0..width {
        for y in 0..height {
            if !near(&buffer[y * width + x], hex) {
                continue;
            }
            let mut run = 0;
            while y + run < height && near(&buffer[(y + run) * width + x], hex) {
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
    assert_eq!(count_near(&buffer, ON_PACE), 0, "green survived in calm");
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
            OVER_PACE
        ),
        "the left half of the pill is not the colour"
    );
    assert!(
        near(&pixel_at(&buffer, (x_max + 9, centre_y)), OVER_PACE_SHADE),
        "the right half of the pill is not the deep shade"
    );
}

fn preview_bar_widths(buffer: &[slint::Rgb8Pixel], y: usize) -> Vec<usize> {
    let row = &buffer[y * PAGE_WIDTH as usize..(y + 1) * PAGE_WIDTH as usize];
    let card = |pixel: &slint::Rgb8Pixel| near(pixel, "#1C1C1E");
    let (Some(first), Some(last)) = (row.iter().position(card), row.iter().rposition(card)) else {
        return Vec::new();
    };
    row[first..=last]
        .split(card)
        .map(<[slint::Rgb8Pixel]>::len)
        .filter(|&width| width > 50)
        .collect()
}

#[test]
fn the_four_preview_columns_share_the_card_width_equally() {
    let rig = rig("preview-equal-columns", "");
    show_appearance(&rig);
    let buffer = render_appearance(&rig);
    let first_bar_row = (0..PAGE_HEIGHT as usize)
        .find(|&y| preview_bar_widths(&buffer, y).len() == 4)
        .expect("a row crossing the four preview bars");
    let widths = preview_bar_widths(&buffer, first_bar_row + 2);
    let spread = widths.iter().max().unwrap() - widths.iter().min().unwrap();
    assert!(spread <= 2, "the preview bars differ in width: {widths:?}");
}
