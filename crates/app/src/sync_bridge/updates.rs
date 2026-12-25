use std::sync::Arc;

use magic_island_ui_kit::update_hub::UpdateHub;
use magic_island_update::{UpdateProgress, Version};

use super::{SyncBridge, lock};

pub(super) trait OwnProgram: Send + Sync {
    fn newest_version(&self) -> Version;
    fn can_install(&self) -> bool;
}

impl OwnProgram for UpdateHub {
    fn newest_version(&self) -> Version {
        self.newest()
    }

    fn can_install(&self) -> bool {
        UpdateHub::can_install(self)
    }
}

impl SyncBridge {
    pub(crate) fn connect_updates(self: &Arc<Self>, updates: &UpdateHub) {
        let _ = self.own_program.set(Box::new(updates.clone()));
        let bridge = Arc::downgrade(self);
        updates.subscribe(move |view| {
            let Some(bridge) = bridge.upgrade() else {
                return false;
            };
            bridge.own_update_changed(view.progress);
            true
        });
    }

    pub(super) fn own_update_changed(&self, progress: Option<UpdateProgress>) {
        *lock(&self.own_update) = progress;
        if let Some(hub) = self.hub() {
            hub.own_update(progress);
        }
    }

    pub(crate) fn take_wanted_update(&self) -> Option<Version> {
        lock(&self.wishes).update.take()
    }
}
