use magic_island_ui_kit::update_hub::{HubView, UpdateHub, UpdateView};
use slint::{ComponentHandle, SharedString};

use crate::{IslandTray, IslandWindow};

pub fn attach_tray(hub: &UpdateHub, tray: &IslandTray) {
    let weak = tray.as_weak();
    hub.subscribe(move |view| {
        if let Some(tray) = weak.upgrade() {
            show_on_tray(&tray, view);
        }
        true
    });
}

pub fn attach_island(hub: &UpdateHub, island: &IslandWindow) {
    let installer = hub.clone();
    island.on_install_update(move || installer.start_install());
    let weak = island.as_weak();
    hub.subscribe(move |view| {
        if let Some(island) = weak.upgrade() {
            show_on_island(&island, view);
        }
        true
    });
}

fn show_on_island(island: &IslandWindow, view: &HubView) {
    let Some(button) = &view.island_button else {
        island.set_update_shown(false);
        return;
    };
    island.set_update_shown(true);
    island.set_update_label(SharedString::from(button.label.as_str()));
    island.set_update_enabled(button.enabled);
}

fn show_on_tray(tray: &IslandTray, view: &HubView) {
    let (available, version) = match &view.update {
        UpdateView::Available(version) => (true, version.clone()),
        UpdateView::Unknown | UpdateView::UpToDate => (false, String::new()),
    };
    tray.set_update_available(available);
    tray.set_update_version(SharedString::from(version));
}
