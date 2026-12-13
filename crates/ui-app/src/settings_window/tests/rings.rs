use super::*;
use crate::LimitInk;
use magic_island_settings::{DEFAULT_LIMIT_COLORS, LimitColors};
use magic_island_shared::color::Rgb;
use slint::Color;

pub(super) const ON_PACE: &str = "#30D158";
pub(super) const LITTLE_LEFT: &str = "#FFD60A";
pub(super) const OVER_PACE: &str = "#FF9F0A";
pub(super) const ALMOST_OUT: &str = "#FF453A";
const CALM_GREY: &str = "#98989F";

pub(super) struct Rig {
    pub(super) island: IslandWindow,
    pub(super) window: AppWindow,
    pub(super) path: PathBuf,
    _scratch: Scratch,
}

pub(super) fn rig(name: &str, file_text: &str) -> Rig {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let scratch = Scratch::new(name);
    let path = scratch.file(file_text);
    let loaded = magic_island_store::load_settings(Some(&path));
    let (events, _received) = mpsc::channel();
    let panel = panel_on_island(
        IslandParts {
            island: island.as_weak(),
            placed: Rc::new(Cell::new(None)),
            switches: bridge::DisplaySwitches::new(SpeedWindowSwitches::default()),
            clock: fixed_clock(),
            odometers: Rc::new(bridge::IslandOdometers::default()),
        },
        Rc::new(RefCell::new(loaded.settings)),
        Some(path.clone()),
        events,
        Arc::new(Mutex::new(Some(snapshot_with(&[])))),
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
    let global = island.global::<magic_island_ui_island::LimitInk>();
    [
        global.get_on_pace(),
        global.get_little_left(),
        global.get_over_pace(),
        global.get_almost_out(),
    ]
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
