use magic_island_update::{UpdateFailure, UpdateNote, UpdateProgress, UpdateStep, Version};

use crate::system::{System, update_note};

pub struct ToldProgress<'a> {
    system: &'a dyn System,
    note: UpdateNote,
    version: Option<Version>,
}

impl ToldProgress<'_> {
    pub fn of(system: &dyn System, version: Option<Version>) -> ToldProgress<'_> {
        ToldProgress {
            system,
            note: update_note(system),
            version,
        }
    }

    pub fn tell(&self, step: UpdateStep) {
        let Some(version) = self.version else {
            return;
        };
        if let Err(error) = self.note.write(UpdateProgress { version, step }) {
            let unknown = "other machines cannot see how this update goes";
            self.system.say(&format!("{unknown}: {error}"));
        }
    }

    pub fn tell_went_back_from(&self, tried: Version) -> UpdateFailure {
        let why = if self.version == Some(tried) {
            UpdateFailure::DidNotStart
        } else {
            UpdateFailure::Other
        };
        self.tell(UpdateStep::Failed(why));
        why
    }

    pub fn forget_untrue(&self, running: Version) {
        let is_untrue = |told: UpdateProgress| {
            told.version <= running || !matches!(told.step, UpdateStep::Failed(_))
        };
        if self.note.read().is_some_and(is_untrue) {
            let _ = self.note.remove();
        }
    }
}
