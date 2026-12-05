use magic_island_core::color::Rgb;
use magic_island_core::settings::{RingPaletteColors, Settings, ring_palette};
use slint::{Color, ComponentHandle};

use crate::{IslandWindow, RingPalette};

pub fn for_settings(settings: &Settings) -> RingPaletteColors {
    ring_palette(
        settings.ring_style.unwrap_or_default(),
        settings.ring_colors.as_ref(),
    )
}

pub fn apply(island: &IslandWindow, colors: &RingPaletteColors) {
    let palette = island.global::<RingPalette>();
    palette.set_outer_calm(to_slint(colors.outer_calm));
    palette.set_inner_calm(to_slint(colors.inner_calm));
    palette.set_outer_on_pace(to_slint(colors.outer_on_pace));
    palette.set_outer_over_pace(to_slint(colors.outer_over_pace));
    palette.set_inner_on_pace(to_slint(colors.inner_on_pace));
    palette.set_inner_over_pace(to_slint(colors.inner_over_pace));
    palette.set_track(to_slint(colors.track));
    palette.set_mark(to_slint(colors.mark));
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
