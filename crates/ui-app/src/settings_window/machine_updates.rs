use magic_island_protocol::{
    HubStatus, MachineStatus, MachineUpdate, MachineWish, WishRefusal, machine_update,
};
use magic_island_settings::{SyncSettings, is_same_machine};
use magic_island_update::{UpdateStep, Version};

use super::SettingsPanel;
use super::machine_text::NOT_CONNECTED;
use crate::{MachineTone, MachineView, UpdateAllView};

#[cfg(test)]
mod tests;

const WORTH_ONE_LINK_FOR_ALL: usize = 2;

pub fn machine_of<'a>(status: Option<&'a HubStatus>, host: &str) -> Option<&'a MachineStatus> {
    let mut machines = status?.machines.iter();
    machines.find(|machine| is_same_machine(&machine.host, host))
}

pub fn update_of(machine: Option<&MachineStatus>, newest: Version) -> Option<MachineUpdate> {
    let machine = machine?;
    machine_update(&machine.link, machine.build.as_ref(), newest)
}

fn present_version(machine: Option<&MachineStatus>) -> Option<Version> {
    Some(machine?.build.as_ref()?.version)
}

pub fn outdated_version(machine: Option<&MachineStatus>, newest: Version) -> Option<Version> {
    match update_of(machine, newest)? {
        MachineUpdate::Offered(_) => present_version(machine),
        MachineUpdate::Running { .. } | MachineUpdate::Failed { .. } => None,
    }
}

pub fn with_update(view: MachineView, update: Option<MachineUpdate>) -> MachineView {
    match update {
        None => view,
        Some(MachineUpdate::Offered(version)) => MachineView {
            update: format!("Update to {version}").into(),
            ..view
        },
        Some(MachineUpdate::Running { version, step }) => MachineView {
            state: running_text(version, step).into(),
            tone: MachineTone::Quiet,
            ..view
        },
        Some(MachineUpdate::Failed { version, failure }) => MachineView {
            state: format!("Update to {version} failed: {failure}").into(),
            tone: MachineTone::Bad,
            update: "Try again".into(),
            ..view
        },
    }
}

fn running_text(version: Version, step: Option<UpdateStep>) -> String {
    match step {
        Some(UpdateStep::Downloading) => format!("Updating to {version} · downloading…"),
        Some(UpdateStep::Installing) => format!("Updating to {version} · installing…"),
        Some(UpdateStep::Failed(_)) | None => format!("Updating to {version}…"),
    }
}

fn outdated_hosts(sync: &SyncSettings, status: Option<&HubStatus>, newest: Version) -> Vec<String> {
    let mut hosts = sync.machines();
    hosts.retain(|host| outdated_version(machine_of(status, host), newest).is_some());
    hosts
}

pub fn update_all_view(
    sync: &SyncSettings,
    status: Option<&HubStatus>,
    newest: Version,
) -> UpdateAllView {
    let count = outdated_hosts(sync, status, newest).len();
    if count < WORTH_ONE_LINK_FOR_ALL {
        return UpdateAllView::default();
    }
    UpdateAllView {
        title: format!("{count} machines have an older version").into(),
        note: format!("Magic Island {newest} is out").into(),
    }
}

fn version_to_ask_for(machine: Option<&MachineStatus>, newest: Version) -> Option<Version> {
    let wanted = match update_of(machine, newest) {
        Some(MachineUpdate::Running { .. }) => return None,
        Some(MachineUpdate::Failed { version, .. }) => version.max(newest),
        Some(MachineUpdate::Offered(_)) | None => newest,
    };
    let has_it = present_version(machine).is_some_and(|present| present >= wanted);
    (!has_it).then_some(wanted)
}

impl SettingsPanel {
    fn ask_to_update(&self, host: &str) -> Result<(), WishRefusal> {
        let control = &self.machines.control;
        let status = control.status();
        let machine = machine_of(status.as_ref(), host);
        match version_to_ask_for(machine, control.newest_version()) {
            Some(version) => control.want(host, MachineWish::Update(version)),
            None => Ok(()),
        }
    }

    pub(super) fn update_machine(&self, host: &str) {
        match self.ask_to_update(host) {
            Ok(()) => self.set_status("", true),
            Err(_) => self.set_status(NOT_CONNECTED, false),
        }
        self.refresh_machines();
    }

    pub(super) fn update_all_machines(&self) {
        let control = &self.machines.control;
        let status = control.status();
        let sync = self.settings.borrow().sync.clone();
        let mut refused = outdated_hosts(&sync, status.as_ref(), control.newest_version());
        refused.retain(|host| self.ask_to_update(host).is_err());
        if refused.is_empty() {
            self.set_status("", true);
        } else {
            self.set_status(&format!("Not connected: {}", refused.join(", ")), false);
        }
        self.refresh_machines();
    }
}
