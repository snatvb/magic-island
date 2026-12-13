use magic_island_ui_kit::update_hub::{HubView, UpdateHub, UpdateView};
use slint::{ComponentHandle, SharedString};

use crate::{AppWindow, UpdateState};

pub fn attach_about(hub: &UpdateHub, window: &AppWindow) {
    let notes = hub.clone();
    window.on_open_release_notes(move || notes.open_release_notes());
    let installer = hub.clone();
    window.on_install_update(move || installer.start_install());
    let checker = hub.clone();
    window.on_check_update(move || checker.check_now());
    let weak = window.as_weak();
    hub.subscribe(move |view| match weak.upgrade() {
        Some(window) => {
            show_on_about(&window, view);
            true
        }
        None => false,
    });
}

fn show_on_about(window: &AppWindow, view: &HubView) {
    let (state, version) = match &view.update {
        UpdateView::Unknown => (UpdateState::Unknown, String::new()),
        UpdateView::UpToDate => (UpdateState::UpToDate, String::new()),
        UpdateView::Available(version) => (UpdateState::Available, version.clone()),
    };
    window.set_update_state(state);
    window.set_update_version(SharedString::from(version));
    window.set_install_label(SharedString::from(view.install.label.as_str()));
    window.set_install_enabled(view.install.enabled);
    window.set_install_error(SharedString::from(view.install.error.as_str()));
    window.set_check_label(SharedString::from(view.check.label));
    window.set_check_enabled(view.check.enabled);
    window.set_check_error(SharedString::from(view.check.error.as_str()));
}
