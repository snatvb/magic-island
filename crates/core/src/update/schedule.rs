use std::time::{Duration, Instant};

use crate::settings::UpdateChannel;

pub const CHECK_EVERY: Duration = Duration::from_secs(3 * 60 * 60);

pub struct CheckSchedule {
    wanted: Option<UpdateChannel>,
    next_due: Instant,
}

impl CheckSchedule {
    pub fn new(now: Instant) -> CheckSchedule {
        CheckSchedule {
            wanted: None,
            next_due: now,
        }
    }

    pub fn check_due(&mut self, now: Instant, wanted: Option<UpdateChannel>) -> bool {
        let Some(channel) = wanted else {
            self.wanted = None;
            return false;
        };
        let asked_now = self.wanted != Some(channel);
        self.wanted = Some(channel);
        let timer_due = now >= self.next_due;
        if !(asked_now || timer_due) {
            return false;
        }
        self.next_due = now + CHECK_EVERY;
        true
    }
}
