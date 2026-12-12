use chrono::{DateTime, Utc};

use super::{Lane, Session};
use crate::turn::TurnState;

impl Session {
    pub fn running_since(&self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        self.turn.running_since(now).or_else(|| {
            self.side_turns
                .values()
                .filter_map(|turn| turn.running_since(now))
                .min()
        })
    }

    pub fn own_running_since(&self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        self.turn.running_since(now).or_else(|| {
            self.side_turns
                .iter()
                .filter(|(lane, _)| matches!(lane, Lane::Child(_)))
                .filter_map(|(_, turn)| turn.running_since(now))
                .min()
        })
    }

    pub fn last_activity(&self) -> Option<DateTime<Utc>> {
        self.turn
            .last_activity()
            .into_iter()
            .chain(
                self.side_turns
                    .values()
                    .filter_map(TurnState::last_activity),
            )
            .max()
    }

    pub fn is_stale(&self, before: DateTime<Utc>, now: DateTime<Utc>) -> bool {
        self.running_since(now).is_none() && self.last_activity().is_none_or(|last| last < before)
    }
}

#[cfg(test)]
mod tests;
