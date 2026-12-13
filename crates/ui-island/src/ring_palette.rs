use magic_island_settings::LimitPalette;
use magic_island_ui_kit::palette::to_slint;
use magic_island_ui_kit::{set_limit_ink, set_ring_inks};
use slint::ComponentHandle;

use crate::{IslandWindow, LimitInk, RingPalette};

pub fn apply(island: &IslandWindow, palette: &LimitPalette) {
    let ring = island.global::<RingPalette>();
    set_ring_inks!(ring, palette);
    ring.set_track(to_slint(palette.track));
    set_limit_ink!(island.global::<LimitInk>(), palette);
}
