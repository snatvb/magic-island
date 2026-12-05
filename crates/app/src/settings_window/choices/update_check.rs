use std::rc::Rc;

use magic_island_core::settings::{CHECK_UPDATES, UpdateCheck};

use super::super::{SettingsPanel, state};
use crate::AppWindow;

impl SettingsPanel {
    pub(super) fn bind_update_check(self: &Rc<Self>, window: &AppWindow) {
        self.bind_choice(
            window,
            &CHECK_UPDATES,
            |window, value| state(window).set_check_updates(value),
            |window, options| state(window).set_check_updates_options(options),
            |window, callback| state(window).on_check_updates_changed(callback),
            SettingsPanel::set_check_updates,
        );
    }

    pub(super) fn set_check_updates(&self, check: UpdateCheck) {
        self.choose(&CHECK_UPDATES, check, |_, _| {});
    }
}
