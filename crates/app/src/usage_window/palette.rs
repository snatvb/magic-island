use magic_island_core::session::Provider;
use slint::ComponentHandle;

use crate::{AppWindow, Theme};

pub(crate) struct Palette {
    claude: slint::Color,
    opencode: slint::Color,
    codex: slint::Color,
    pub(super) types: [slint::Color; 5],
}

pub(super) fn provider_colour(palette: &Palette, provider: Provider) -> slint::Color {
    match provider {
        Provider::Claude => palette.claude,
        Provider::OpenCode => palette.opencode,
        Provider::Codex => palette.codex,
    }
}

pub(super) fn palette(window: &AppWindow) -> Palette {
    let theme = window.global::<Theme>();
    Palette {
        claude: theme.get_claude(),
        opencode: theme.get_blue(),
        codex: theme.get_codex(),
        types: [
            theme.get_speed(),
            theme.get_green(),
            theme.get_purple(),
            theme.get_orange(),
            theme.get_secondary(),
        ],
    }
}
