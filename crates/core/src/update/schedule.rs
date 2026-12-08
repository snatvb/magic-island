use std::time::{Duration, Instant};

use crate::settings::UpdateChannel;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CheckPlan {
    pub channel: UpdateChannel,
    pub every: Duration,
}

#[derive(Default)]
pub struct CheckSchedule {
    wanted: Option<UpdateChannel>,
    last_check: Option<Instant>,
}

impl CheckSchedule {
    pub fn check_due(&mut self, now: Instant, plan: Option<CheckPlan>) -> bool {
        let Some(plan) = plan else {
            self.wanted = None;
            return false;
        };
        let asked_now = self.wanted != Some(plan.channel);
        self.wanted = Some(plan.channel);
        let timer_due = self.last_check.is_none_or(|last| now >= last + plan.every);
        if !(asked_now || timer_due) {
            return false;
        }
        self.last_check = Some(now);
        true
    }
}
