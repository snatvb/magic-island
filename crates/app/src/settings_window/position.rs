use std::io;
use std::rc::Rc;

use magic_island_core::settings::{Placement, Position};
use slint::{ComponentHandle, SharedString};

use super::{SettingsPanel, state};
use crate::AppWindow;
use crate::config;
use crate::placement::replace_from_settings;
use crate::platform::{DRAG_KEYS, HAS_MENU_BAR};

impl SettingsPanel {
    pub(super) fn bind_position(self: &Rc<Self>, window: &AppWindow) {
        let for_position = Rc::clone(self);
        state(window).on_reset_position(move || {
            for_position.reset_position();
        });
        let for_menu_bar = Rc::clone(self);
        state(window).on_menu_bar_toggled(move |on| {
            for_menu_bar.set_menu_bar(on);
        });
        state(window).set_menu_bar_available(menu_bar_switch_available(HAS_MENU_BAR));
        state(window).set_drag_keys(SharedString::from(DRAG_KEYS));
        self.refresh_menu_bar_switch();
    }

    pub(super) fn refresh_menu_bar_switch(&self) {
        if let Some(window) = self.shown() {
            let in_menu_bar = self.settings.borrow().position.placement == Placement::MenuBar;
            state(&window).set_menu_bar_on(in_menu_bar);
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

    fn set_menu_bar(&self, on: bool) {
        if !on {
            self.reset_position();
            return;
        }
        let position = Position {
            monitor: None,
            placement: Placement::MenuBar,
        };
        let saved = self.apply_position(&position);
        match saved {
            Some(Err(error)) => self.set_status(
                &format!("The island sits in the menu bar; not saved: {error}"),
                false,
            ),
            _ => self.set_status("✓ The island sits in the menu bar", true),
        }
    }

    fn apply_position(&self, position: &Position) -> Option<io::Result<()>> {
        self.settings.borrow_mut().position = position.clone();
        if let Some(island) = self.island.upgrade() {
            let scale = island.window().scale_factor() as f64;
            replace_from_settings(&island, &self.placed, position, scale);
        }
        self.refresh_menu_bar_switch();
        self.settings_file
            .as_deref()
            .map(|path| config::save_position(path, position))
    }
}

fn menu_bar_switch_available(has_menu_bar: bool) -> bool {
    has_menu_bar
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_bar_switch_is_offered_only_where_the_platform_has_a_menu_bar() {
        for (has_menu_bar, offered) in [(true, true), (false, false)] {
            assert_eq!(
                menu_bar_switch_available(has_menu_bar),
                offered,
                "has_menu_bar {has_menu_bar}"
            );
        }
    }
}
