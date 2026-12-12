use std::collections::{BTreeSet, VecDeque};

use chrono::{DateTime, TimeDelta, Utc};

use crate::record::TaskChanges;

pub(super) const QUIET_LIMIT: TimeDelta = TimeDelta::minutes(30);
const EARLY_ENDS_KEPT: usize = 16;

#[derive(Debug, Default)]
pub(super) struct BackgroundTasks {
    running: BTreeSet<String>,
    ended_before_start: VecDeque<String>,
    turn_ended: bool,
}

pub(super) struct TaskUpdate {
    pub(super) hold: Option<Option<TimeDelta>>,
    pub(super) wait_over: bool,
}

impl BackgroundTasks {
    pub(super) fn update(
        &mut self,
        changes: TaskChanges,
        at: Option<DateTime<Utc>>,
        last_record_at: Option<DateTime<Utc>>,
    ) -> TaskUpdate {
        let held_before = self.holds_turn();
        if quiet_for_limit(at, last_record_at) {
            self.running.clear();
            self.ended_before_start.clear();
        }
        for started in changes.started {
            self.start(started);
        }
        for ended in changes.ended {
            self.end(ended);
        }
        let wait_over = self.turn_ended && !self.holds_turn();
        if wait_over {
            self.turn_ended = false;
        }
        let holds = self.holds_turn();
        TaskUpdate {
            hold: (holds != held_before).then(|| holds.then_some(QUIET_LIMIT)),
            wait_over,
        }
    }

    fn start(&mut self, task: String) {
        match self
            .ended_before_start
            .iter()
            .position(|ended| *ended == task)
        {
            Some(early) => {
                self.ended_before_start.remove(early);
            }
            None => {
                self.running.insert(task);
            }
        }
    }

    fn end(&mut self, task: String) {
        if self.running.remove(&task) {
            return;
        }
        self.ended_before_start.push_front(task);
        self.ended_before_start.truncate(EARLY_ENDS_KEPT);
    }

    fn holds_turn(&self) -> bool {
        !self.running.is_empty()
    }

    pub(super) fn end_turn(&mut self) -> bool {
        self.turn_ended = self.holds_turn();
        self.turn_ended
    }

    pub(super) fn stop_waiting(&mut self) {
        self.turn_ended = false;
    }
}

fn quiet_for_limit(at: Option<DateTime<Utc>>, last_record_at: Option<DateTime<Utc>>) -> bool {
    match (at, last_record_at) {
        (Some(at), Some(last)) => at - last >= QUIET_LIMIT,
        _ => false,
    }
}

#[cfg(test)]
mod tests;
