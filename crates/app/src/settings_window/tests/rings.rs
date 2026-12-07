use super::*;
use crate::RingPalette;
use magic_island_core::color::Rgb;
use magic_island_core::settings::{DEFAULT_RING_COLORS, RingColors};
use slint::Color;

const CALM_OUTER: &str = "#98989F";
const DEFAULT_OUTER_ON_PACE: &str = "#30D158";

struct Rig {
    island: IslandWindow,
    window: AppWindow,
    path: PathBuf,
    _scratch: Scratch,
}

fn rig(name: &str, file_text: &str) -> Rig {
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
            switches: bridge::DisplaySwitches::from_settings(
                &Settings::default(),
                SpeedWindowSwitches::default(),
            ),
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

fn island_palette(island: &IslandWindow) -> [Color; 8] {
    let palette = island.global::<RingPalette>();
    [
        palette.get_outer_calm(),
        palette.get_inner_calm(),
        palette.get_outer_on_pace(),
        palette.get_outer_over_pace(),
        palette.get_inner_on_pace(),
        palette.get_inner_over_pace(),
        palette.get_track(),
        palette.get_mark(),
    ]
}

fn color(hex: &str) -> Color {
    let rgb = Rgb::from_hex(hex).expect("a valid hex color");
    Color::from_rgb_u8(rgb.red, rgb.green, rgb.blue)
}

fn saved(rig: &Rig) -> Settings {
    Settings::from_toml(&std::fs::read_to_string(&rig.path).unwrap()).unwrap()
}

#[test]
fn choosing_calm_applies_the_calm_palette_to_the_island_and_saves_it() {
    let rig = rig("rings-calm", "");

    state(&rig.window).invoke_ring_style_chosen(1);

    assert_eq!(
        rig.island.global::<RingPalette>().get_outer_on_pace(),
        color(CALM_OUTER)
    );
    let text = std::fs::read_to_string(&rig.path).unwrap();
    assert!(text.contains("ring_style = \"calm\""), "{text}");
}

#[test]
fn choosing_custom_without_stored_colors_stores_the_default_pace_colors() {
    let rig = rig("rings-custom-start", "");

    state(&rig.window).invoke_ring_style_chosen(2);

    assert_eq!(saved(&rig).ring_colors, Some(DEFAULT_RING_COLORS));
    assert_eq!(
        rig.island.global::<RingPalette>().get_outer_on_pace(),
        color(DEFAULT_OUTER_ON_PACE)
    );
}

#[test]
fn a_picked_color_changes_only_its_own_ring_color() {
    let rig = rig("rings-picked", "");
    state(&rig.window).invoke_ring_style_chosen(2);
    let before = island_palette(&rig.island);

    state(&rig.window).invoke_ring_edited(3, Color::from_rgb_u8(1, 2, 3));

    let after = island_palette(&rig.island);
    let changed: Vec<usize> = (0..before.len())
        .filter(|index| before[*index] != after[*index])
        .collect();
    assert_eq!(changed, vec![5]);
    assert_eq!(after[5], Color::from_rgb_u8(1, 2, 3));
    assert_eq!(
        saved(&rig).ring_colors,
        Some(RingColors {
            inner_over_pace: Rgb {
                red: 1,
                green: 2,
                blue: 3,
            },
            ..DEFAULT_RING_COLORS
        })
    );
}

#[test]
fn a_valid_hex_entry_is_an_edit_and_an_invalid_one_keeps_the_colors() {
    let rig = rig("rings-hex", "");
    state(&rig.window).invoke_ring_style_chosen(2);
    let before = island_palette(&rig.island);
    let saved_before = std::fs::read_to_string(&rig.path).unwrap();

    state(&rig.window).invoke_ring_hex_entered(0, "#30D15".into());
    assert_eq!(island_palette(&rig.island), before);
    assert_eq!(std::fs::read_to_string(&rig.path).unwrap(), saved_before);

    state(&rig.window).invoke_ring_hex_entered(2, "#112233".into());
    assert_eq!(
        rig.island.global::<RingPalette>().get_inner_on_pace(),
        color("#112233")
    );
}

#[test]
fn switching_custom_to_default_and_back_restores_the_stored_colors() {
    let rig = rig("rings-switch", "");
    state(&rig.window).invoke_ring_style_chosen(2);
    state(&rig.window).invoke_ring_edited(0, Color::from_rgb_u8(1, 2, 3));

    state(&rig.window).invoke_ring_style_chosen(0);
    assert_eq!(
        rig.island.global::<RingPalette>().get_outer_on_pace(),
        color(DEFAULT_OUTER_ON_PACE)
    );
    assert!(saved(&rig).ring_colors.is_some());

    state(&rig.window).invoke_ring_style_chosen(2);
    assert_eq!(
        rig.island.global::<RingPalette>().get_outer_on_pace(),
        Color::from_rgb_u8(1, 2, 3)
    );
}

const PAGE_WIDTH: u32 = 880;
const PAGE_HEIGHT: u32 = 660;
const SWATCH_TOLERANCE: u8 = 3;

fn appearance_page_with_blue_swatch(name: &str) -> Rig {
    let rig = rig(name, "");
    state(&rig.window).invoke_ring_style_chosen(2);
    rig.window.set_page(Page::Appearance);
    state(&rig.window).set_ring_outer_on_pace(Color::from_rgb_u8(0, 0, 255));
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
