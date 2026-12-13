use magic_island_settings::LimitPalette;
use magic_island_ui_kit::{set_limit_ink, set_ring_inks};
use slint::ComponentHandle;

use crate::{AppWindow, LimitInk, RingPalette};

pub fn apply_to_app(window: &AppWindow, palette: &LimitPalette) {
    set_limit_ink!(window.global::<LimitInk>(), palette);
    set_ring_inks!(window.global::<RingPalette>(), palette);
}
