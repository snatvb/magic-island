pub use magic_island_settings::LimitPalette;
use magic_island_settings::{DEFAULT_OVERRUN_COLOR, Settings, limit_palette};
use magic_island_shared::color::Rgb;
use slint::Color;

pub fn for_settings(settings: &Settings) -> LimitPalette {
    LimitPalette {
        overrun: settings.overrun_color.unwrap_or(DEFAULT_OVERRUN_COLOR),
        ..limit_palette(
            settings.ring_style.unwrap_or_default(),
            settings.limit_colors.as_ref(),
        )
    }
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

#[macro_export]
macro_rules! set_ring_inks {
    ($palette:expr, $colors:expr) => {{
        let palette = &$palette;
        let colors: &$crate::palette::LimitPalette = $colors;
        palette.set_outer_calm($crate::palette::to_slint(colors.outer_calm));
        palette.set_inner_calm($crate::palette::to_slint(colors.inner_calm));
        palette.set_mark($crate::palette::to_slint(colors.mark));
    }};
}

#[macro_export]
macro_rules! set_limit_ink {
    ($ink:expr, $colors:expr) => {{
        let ink = &$ink;
        let colors: &$crate::palette::LimitPalette = $colors;
        ink.set_on_pace($crate::palette::to_slint(colors.on_pace));
        ink.set_little_left($crate::palette::to_slint(colors.little_left));
        ink.set_over_pace($crate::palette::to_slint(colors.over_pace));
        ink.set_almost_out($crate::palette::to_slint(colors.almost_out));
        ink.set_overrun($crate::palette::to_slint(colors.overrun));
    }};
}
