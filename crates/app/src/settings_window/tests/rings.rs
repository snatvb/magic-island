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
