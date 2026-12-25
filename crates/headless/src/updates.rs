use std::time::{Duration, Instant};

use magic_island_sync::own_version;
use magic_island_update::{UpdateFailure, UpdateNote, UpdateProgress, UpdateStep, Version};

#[cfg(test)]
pub(crate) mod tests;

const LOOK_EVERY: Duration = Duration::from_secs(1);
const LOOK_FOR: Duration = Duration::from_secs(6 * 60);

pub trait Updater {
    fn is_updating(&self) -> bool;
    fn start(&self, version: Version) -> Result<(), String>;
}

pub struct OwnUpdates {
    pub note: UpdateNote,
    pub updater: Box<dyn Updater>,
}

#[derive(Clone, Copy)]
struct Watch {
    next_look: Instant,
    ends_at: Instant,
}

struct Waiting {
    version: Version,
    watch: Watch,
}

impl Watch {
    fn from(now: Instant) -> Watch {
        Watch {
            next_look: now + LOOK_EVERY,
            ends_at: now + LOOK_FOR,
        }
    }
}

pub(crate) struct ToldUpdates {
    own: OwnUpdates,
    told: Option<UpdateProgress>,
    watch: Option<Watch>,
    waiting: Option<Waiting>,
}

impl ToldUpdates {
    pub fn at_start(own: OwnUpdates, now: Instant) -> ToldUpdates {
        let failure = own.note.failure_at_start(own_version());
        let mut updates = ToldUpdates {
            told: failure,
            own,
            watch: None,
            waiting: None,
        };
        if let Some(ongoing) = updates.own.note.read().filter(|_| failure.is_none()) {
            updates.go_on_with(ongoing, now);
        }
        updates
    }

    fn go_on_with(&mut self, ongoing: UpdateProgress, now: Instant) {
        if !self.own.updater.is_updating() {
            let _ = self.own.note.remove();
        } else if ongoing.version > own_version() {
            self.told = Some(ongoing);
            self.watch = Some(Watch::from(now));
        }
    }

    pub fn told(&self) -> Option<UpdateProgress> {
        self.told
    }

    pub fn time_to_look(&self, now: Instant) -> Option<Duration> {
        let waiting = self.waiting.as_ref().map(|waiting| waiting.watch);
        let looks = self.watch.into_iter().chain(waiting);
        let next_look = looks.map(|watch| watch.next_look).min()?;
        Some(next_look.saturating_duration_since(now))
    }

    pub fn start(&mut self, version: Version, now: Instant, tell: &dyn Fn(Option<UpdateProgress>)) {
        if self.own.updater.is_updating() {
            if self.watch.is_none() {
                self.wait_for_the_turn_of(version, now);
            }
            return;
        }
        self.waiting = None;
        let progress = |step| UpdateProgress { version, step };
        let downloading = progress(UpdateStep::Downloading);
        let is_written = self.own.note.write(downloading);
        if let Err(error) = &is_written {
            log_line!("update to {version}: other machines cannot see how it goes: {error}");
        }
        self.told = is_written.is_ok().then_some(downloading);
        self.watch = self.told.map(|_| Watch::from(now));
        tell(Some(downloading));
        if let Err(reason) = self.own.updater.start(version) {
            log_line!("update to {version} cannot start: {reason}");
            let failed = progress(UpdateStep::Failed(UpdateFailure::Other));
            let _ = self.own.note.write(failed);
            self.told = Some(failed);
            self.watch = None;
        }
    }

    fn wait_for_the_turn_of(&mut self, version: Version, now: Instant) {
        let before = self.waiting.take().map(|waiting| waiting.version);
        self.waiting = Some(Waiting {
            version: before.map_or(version, |before| before.max(version)),
            watch: Watch::from(now),
        });
    }

    pub fn look(&mut self, now: Instant, tell: &dyn Fn(Option<UpdateProgress>)) {
        self.look_at_the_note(now);
        self.start_what_waits(now, tell);
    }

    fn start_what_waits(&mut self, now: Instant, tell: &dyn Fn(Option<UpdateProgress>)) {
        let is_due = |waiting: &mut Waiting| now >= waiting.watch.next_look;
        let Some(mut waiting) = self.waiting.take_if(is_due) else {
            return;
        };
        if !self.own.updater.is_updating() {
            self.start(waiting.version, now, tell);
        } else if now < waiting.watch.ends_at {
            waiting.watch.next_look = now + LOOK_EVERY;
            self.waiting = Some(waiting);
        }
    }

    fn look_at_the_note(&mut self, now: Instant) {
        let Some(watch) = self.watch.as_mut().filter(|watch| now >= watch.next_look) else {
            return;
        };
        watch.next_look = now + LOOK_EVERY;
        let is_late = now >= watch.ends_at;
        self.told = self.own.note.read().map(|seen| match seen.step {
            UpdateStep::Downloading | UpdateStep::Installing if is_late => UpdateProgress {
                step: UpdateStep::Failed(UpdateFailure::Other),
                ..seen
            },
            _ => seen,
        });
        let is_over = |told: UpdateProgress| matches!(told.step, UpdateStep::Failed(_));
        if self.told.is_none_or(is_over) {
            self.watch = None;
        }
    }
}
