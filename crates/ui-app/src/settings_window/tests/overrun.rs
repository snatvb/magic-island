use super::rings::{ALMOST_OUT, Rig, color, rgb, rig, saved};
use super::*;
use crate::LimitInk;
use magic_island_settings::{DEFAULT_LIMIT_COLORS, RingStyle};

const OVERRUN_SLOT: i32 = 4;
const CUSTOM_STYLE: i32 = 2;

fn overrun_inks(rig: &Rig) -> [slint::Color; 2] {
    [
        rig.island
            .global::<magic_island_ui_island::LimitInk>()
            .get_overrun(),
        rig.window.global::<LimitInk>().get_overrun(),
    ]
}

#[test]
fn the_overrun_colour_paints_both_windows_and_saves_apart_from_the_preset() {
    let rig = rig("overrun-edit", "ring_style = \"calm\"\n");

    state(&rig.window).invoke_ring_edited(OVERRUN_SLOT, color("#0A84FF"));

    assert_eq!(overrun_inks(&rig), [color("#0A84FF"); 2]);
    let stored = saved(&rig);
    assert_eq!(stored.overrun_color, Some(rgb("#0A84FF")));
    assert_eq!(stored.ring_style, Some(RingStyle::Calm));
    assert_eq!(stored.limit_colors, None);
    assert!(state(&rig.window).get_overrun_changed());
    state(&rig.window).invoke_ring_style_chosen(CUSTOM_STYLE);
    assert_eq!(overrun_inks(&rig), [color("#0A84FF"); 2]);
}

#[test]
fn resetting_the_overrun_colour_removes_it_from_the_file_and_paints_red() {
    let rig = rig("overrun-reset", "overrun_color = \"#0A84FF\"\n");
    assert!(state(&rig.window).get_overrun_changed());

    state(&rig.window).invoke_overrun_reset();

    assert_eq!(overrun_inks(&rig), [color(ALMOST_OUT); 2]);
    let text = std::fs::read_to_string(&rig.path).unwrap();
    assert!(!text.contains("overrun_color"), "{text}");
    assert!(!state(&rig.window).get_overrun_changed());
}

#[test]
fn resetting_custom_colours_restores_the_defaults_and_keeps_the_custom_style() {
    let rig = rig("custom-reset", "");
    state(&rig.window).invoke_ring_style_chosen(CUSTOM_STYLE);
    assert!(!state(&rig.window).get_limit_colors_changed());
    state(&rig.window).invoke_ring_edited(1, color("#123456"));
    state(&rig.window).invoke_ring_edited(OVERRUN_SLOT, color("#0A84FF"));
    assert!(state(&rig.window).get_limit_colors_changed());

    state(&rig.window).invoke_limit_colors_reset();

    let stored = saved(&rig);
    assert_eq!(stored.limit_colors, Some(DEFAULT_LIMIT_COLORS));
    assert_eq!(stored.ring_style, Some(RingStyle::Custom));
    assert_eq!(stored.overrun_color, Some(rgb("#0A84FF")));
    assert!(!state(&rig.window).get_limit_colors_changed());
}
