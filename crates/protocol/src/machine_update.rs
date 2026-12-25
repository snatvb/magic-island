use magic_island_update::{UpdateFailure, UpdateProgress, UpdateStep, Version};

use crate::{AskedUpdate, LinkStatus, PeerBuild};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MachineUpdate {
    Offered(Version),
    Running {
        version: Version,
        step: Option<UpdateStep>,
    },
    Failed {
        version: Version,
        failure: UpdateFailure,
    },
}

pub fn machine_update(
    link: &LinkStatus,
    build: Option<&PeerBuild>,
    newest: Version,
) -> Option<MachineUpdate> {
    let build = build.filter(|build| build.takes_update)?;
    let told = build
        .progress
        .filter(|progress| progress.version > build.version);
    if let Some(asked) = build.asked.filter(|asked| !has_failed(asked, told)) {
        return Some(state_of(asked, told));
    }
    match told {
        Some(UpdateProgress {
            version,
            step: UpdateStep::Failed(failure),
        }) if newest <= version => Some(MachineUpdate::Failed { version, failure }),
        Some(UpdateProgress {
            version,
            step: step @ (UpdateStep::Downloading | UpdateStep::Installing),
        }) => Some(MachineUpdate::Running {
            version,
            step: Some(step),
        }),
        _ => {
            let is_linked = matches!(link, LinkStatus::Connected { .. });
            let hears_us = is_linked || build.speaks_other_protocol;
            (hears_us && build.version < newest).then_some(MachineUpdate::Offered(newest))
        }
    }
}

fn has_failed(asked: &AskedUpdate, told: Option<UpdateProgress>) -> bool {
    told.is_some_and(|told| {
        told.version == asked.version && matches!(told.step, UpdateStep::Failed(_))
    })
}

fn state_of(asked: AskedUpdate, told: Option<UpdateProgress>) -> MachineUpdate {
    let version = asked.version;
    if asked.is_overdue {
        let failure = UpdateFailure::NoAnswer;
        return MachineUpdate::Failed { version, failure };
    }
    let told = told.filter(|told| told.version == version);
    MachineUpdate::Running {
        version,
        step: told.map(|told| told.step),
    }
}
