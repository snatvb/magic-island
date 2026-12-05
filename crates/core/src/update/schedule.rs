use std::time::{Duration, Instant};

pub const CHECK_EVERY: Duration = Duration::from_secs(3 * 60 * 60);

pub struct CheckSchedule {
    enabled: bool,
    next_due: Instant,
}

impl CheckSchedule {
    pub fn new(now: Instant) -> CheckSchedule {
        CheckSchedule {
            enabled: false,
            next_due: now,
        }
    }

    pub fn check_due(&mut self, now: Instant, enabled: bool) -> bool {
        let turned_on = enabled && !self.enabled;
        self.enabled = enabled;
        let timer_due = now >= self.next_due;
        if !enabled || !(turned_on || timer_due) {
            return false;
        }
        self.next_due = now + CHECK_EVERY;
        true
    }
}
