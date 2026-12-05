use std::rc::Rc;

use magic_island_core::settings::Position;
use slint::ComponentHandle;

use super::{SettingsPanel, state};
use crate::AppWindow;
use crate::config;
use crate::placement::replace_from_settings;

impl SettingsPanel {
    pub(super) fn bind_position(self: &Rc<Self>, window: &AppWindow) {
        let for_position = Rc::clone(self);
        state(window).on_reset_position(move || {
            for_position.reset_position();
        });
    }

    pub(super) fn reset_position(&self) {
        let position = Position::default();
        self.settings.borrow_mut().position = position.clone();
        if let Some(island) = self.island.upgrade() {
            let scale = island.window().scale_factor() as f64;
            replace_from_settings(&island, &self.placed, &position, scale);
        }
        let saved = self
            .settings_file
            .as_deref()
            .map(|path| config::save_position(path, &position));
        match saved {
            Some(Err(error)) => self.set_status(
                &format!("The island is back at the top center; not saved: {error}"),
                false,
            ),
            _ => self.set_status("✓ The island is back at the top center", true),
        }
    }
}
