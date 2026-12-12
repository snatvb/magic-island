use slint::ComponentHandle;

use crate::{AppWindow, Theme};

pub(crate) struct Palette {
    pub(super) types: [slint::Color; 5],
}

pub(super) fn palette(window: &AppWindow) -> Palette {
    let theme = window.global::<Theme>();
    Palette {
        types: [
            theme.get_speed(),
            theme.get_green(),
            theme.get_purple(),
            theme.get_orange(),
            theme.get_secondary(),
        ],
    }
}
