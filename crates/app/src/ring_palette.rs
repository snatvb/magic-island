use magic_island_core::color::Rgb;
use magic_island_core::settings::{DEFAULT_OVERRUN_COLOR, LimitPalette, Settings, limit_palette};
use slint::{Color, ComponentHandle};

use crate::{AppWindow, IslandWindow, LimitInk, RingPalette};

pub fn for_settings(settings: &Settings) -> LimitPalette {
    LimitPalette {
        overrun: settings.overrun_color.unwrap_or(DEFAULT_OVERRUN_COLOR),
        ..limit_palette(
            settings.ring_style.unwrap_or_default(),
            settings.limit_colors.as_ref(),
        )
    }
}

pub fn apply(island: &IslandWindow, palette: &LimitPalette) {
    set_ring_palette(&island.global::<RingPalette>(), palette);
    set_limit_ink(&island.global::<LimitInk>(), palette);
}

pub fn apply_to_app(window: &AppWindow, palette: &LimitPalette) {
    set_limit_ink(&window.global::<LimitInk>(), palette);
    set_ring_inks(&window.global::<RingPalette>(), palette);
}

fn set_ring_palette(palette: &RingPalette, colors: &LimitPalette) {
    set_ring_inks(palette, colors);
    palette.set_track(to_slint(colors.track));
}

fn set_ring_inks(palette: &RingPalette, colors: &LimitPalette) {
    palette.set_outer_calm(to_slint(colors.outer_calm));
    palette.set_inner_calm(to_slint(colors.inner_calm));
    palette.set_mark(to_slint(colors.mark));
}

fn set_limit_ink(ink: &LimitInk, colors: &LimitPalette) {
    ink.set_on_pace(to_slint(colors.on_pace));
    ink.set_little_left(to_slint(colors.little_left));
    ink.set_over_pace(to_slint(colors.over_pace));
    ink.set_almost_out(to_slint(colors.almost_out));
    ink.set_overrun(to_slint(colors.overrun));
}

pub fn to_slint(rgb: Rgb) -> Color {
    Color::from_rgb_u8(rgb.red, rgb.green, rgb.blue)
}

pub fn from_slint(color: Color) -> Rgb {
    Rgb {
        red: color.red(),
        green: color.green(),
        blue: color.blue(),
    }
}
