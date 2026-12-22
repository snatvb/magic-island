use std::path::PathBuf;
use std::rc::Rc;

use magic_island_store::{
    cursor_key_file, load_cursor_key, remove_cursor_key, save_cursor_key, usable_cursor_key,
};
use magic_island_ui_kit::platform;

use super::{SettingsPanel, state};
use crate::AppWindow;

const KEY_PAGE: &str = "https://cursor.com/dashboard/api";

impl SettingsPanel {
    pub(super) fn bind_cursor_key(self: &Rc<Self>, window: &AppWindow) {
        let for_entry = Rc::clone(self);
        state(window).on_cursor_key_entered(move |text| for_entry.enter_cursor_key(&text));
        let for_removal = Rc::clone(self);
        state(window).on_cursor_key_removed(move || for_removal.forget_cursor_key());
        state(window).on_cursor_key_page_opened(|| {
            if let Err(error) = platform::open_url(KEY_PAGE) {
                log_line!("cursor key page: {error}");
            }
        });
        self.show_cursor_key(window);
    }

    fn cursor_key_file(&self) -> Option<PathBuf> {
        self.settings_file.as_deref().map(cursor_key_file)
    }

    fn enter_cursor_key(&self, text: &str) {
        if text.trim().is_empty() {
            return;
        }
        let Some(key) = usable_cursor_key(text) else {
            self.set_status("Not saved: this is not an API key", false);
            return;
        };
        self.finish_cursor_key_change(|file| save_cursor_key(file, key));
    }

    fn forget_cursor_key(&self) {
        self.finish_cursor_key_change(remove_cursor_key);
    }

    fn finish_cursor_key_change(
        &self,
        change: impl FnOnce(&std::path::Path) -> std::io::Result<()>,
    ) {
        let Some(file) = self.cursor_key_file() else {
            self.set_status("Not saved: the settings file could not be read", false);
            return;
        };
        match change(&file) {
            Ok(()) => self.set_status("✓ Saved", true),
            Err(error) => self.set_status(&format!("Not saved: {error}"), false),
        }
        if let Some(window) = self.shown() {
            self.show_cursor_key(&window);
        }
        self.request_limits_refresh();
    }

    fn show_cursor_key(&self, window: &AppWindow) {
        let saved = self
            .cursor_key_file()
            .is_some_and(|file| load_cursor_key(&file).is_some());
        state(window).set_cursor_key_saved(saved);
    }
}
