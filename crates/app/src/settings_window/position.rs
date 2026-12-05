use std::io;
use std::rc::Rc;

use magic_island_core::settings::{Placement, Position};
use slint::ComponentHandle;

use super::{SettingsPanel, state};
use crate::AppWindow;
use crate::config;
use crate::placement::replace_from_settings;
use crate::platform::{Monitor, monitors};

impl SettingsPanel {
    pub(super) fn bind_position(self: &Rc<Self>, window: &AppWindow) {
        let for_position = Rc::clone(self);
        state(window).on_reset_position(move || {
            for_position.reset_position();
        });
        let for_notch = Rc::clone(self);
        state(window).on_notch_toggled(move |on| {
            for_notch.set_notch(on);
        });
        state(window).set_notch_available(notch_available(&monitors()));
        self.refresh_notch_switch();
    }

    pub(super) fn refresh_notch_switch(&self) {
        if let Some(window) = self.shown() {
            let in_notch = self.settings.borrow().position.placement == Placement::Notch;
            state(&window).set_notch_on(in_notch);
        }
    }

    pub(super) fn reset_position(&self) {
        let saved = self.apply_position(&Position::default());
        match saved {
            Some(Err(error)) => self.set_status(
                &format!("The island is back at the top center; not saved: {error}"),
                false,
            ),
            _ => self.set_status("✓ The island is back at the top center", true),
        }
    }

    fn set_notch(&self, on: bool) {
        if !on {
            self.reset_position();
            return;
        }
        let position = Position {
            monitor: None,
            placement: Placement::Notch,
        };
        let saved = self.apply_position(&position);
        match saved {
            Some(Err(error)) => self.set_status(
                &format!("The island sits in the camera notch; not saved: {error}"),
                false,
            ),
            _ => self.set_status("✓ The island sits in the camera notch", true),
        }
    }

    fn apply_position(&self, position: &Position) -> Option<io::Result<()>> {
        self.settings.borrow_mut().position = position.clone();
        if let Some(island) = self.island.upgrade() {
            let scale = island.window().scale_factor() as f64;
            replace_from_settings(&island, &self.placed, position, scale);
        }
        self.refresh_notch_switch();
        self.settings_file
            .as_deref()
            .map(|path| config::save_position(path, position))
    }
}

pub(super) fn notch_available(monitors: &[Monitor]) -> bool {
    monitors.iter().any(|monitor| monitor.camera.is_some())
}
