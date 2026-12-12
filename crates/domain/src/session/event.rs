use chrono::{DateTime, TimeDelta, Utc};

use super::answers::key_hash;
use super::message::StoredMessage;
use super::{Session, unpriced_totals};
use crate::turn::{TurnEvent, TurnState};
use magic_island_pricing::{Speed, TokenUsage};

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Lane {
    Main,
    Subagent(String),
    Child(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct SessionTotals {
    pub model: Option<String>,
    pub reported_cost: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AnswerRecord {
    pub lane: Lane,
    pub key: String,
    pub at: DateTime<Utc>,
    pub model: String,
    pub speed: Speed,
    pub usage: TokenUsage,
    pub reported_cost: Option<f64>,
    pub started: Option<DateTime<Utc>>,
    pub completed: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SessionEvent {
    Cwd(String),
    Title {
        lane: Lane,
        title: String,
    },
    Model {
        lane: Lane,
        model: String,
    },
    Totals {
        lane: Lane,
        totals: Option<SessionTotals>,
    },
    Turn {
        lane: Lane,
        event: TurnEvent,
    },
    RestartTurn {
        lane: Lane,
        at: DateTime<Utc>,
    },
    Hold {
        lane: Lane,
        quiet_limit: Option<TimeDelta>,
    },
    Answer(AnswerRecord),
    SubSessionAnswer {
        child: String,
        key: String,
    },
    ResetLane(Lane),
}

impl Session {
    pub fn apply_event(&mut self, event: SessionEvent) {
        match event {
            SessionEvent::Cwd(cwd) => self.cwd = Some(cwd),
            SessionEvent::Title {
                lane: Lane::Main,
                title,
            } => self.title = Some(title),
            SessionEvent::Title { lane, title } => {
                self.lane_titles.insert(lane, title);
            }
            SessionEvent::Model {
                lane: Lane::Main,
                model,
            } => self.model = Some(model),
            SessionEvent::Model { lane, model } => {
                self.lane_models.insert(lane, model);
            }
            SessionEvent::Totals {
                lane: Lane::Main,
                totals,
            } => self.totals = Some(totals.unwrap_or_else(unpriced_totals)),
            SessionEvent::Totals { lane, totals } => {
                self.lane_totals
                    .insert(lane, totals.unwrap_or_else(unpriced_totals));
            }
            SessionEvent::Turn { lane, event } => self.lane_turn(&lane).apply(event),
            SessionEvent::RestartTurn {
                lane: Lane::Main,
                at,
            } => self.turn = restarted_turn(at),
            SessionEvent::RestartTurn { lane, at } => {
                self.side_turns.insert(lane, restarted_turn(at));
            }
            SessionEvent::Hold { lane, quiet_limit } => self.lane_turn(&lane).hold(quiet_limit),
            SessionEvent::Answer(answer) => self.store_answer(answer),
            SessionEvent::SubSessionAnswer { child, key } => {
                self.note_sub_session_answer(child, key_hash(&key));
            }
            SessionEvent::ResetLane(lane) => self.reset_lane(lane),
        }
    }

    pub fn apply_events(&mut self, events: impl IntoIterator<Item = SessionEvent>) {
        for event in events {
            self.apply_event(event);
        }
    }

    pub(super) fn lane_turn(&mut self, lane: &Lane) -> &mut TurnState {
        match lane {
            Lane::Main => &mut self.turn,
            other => self.side_turns.entry(other.clone()).or_default(),
        }
    }

    pub(super) fn store_answer(&mut self, answer: AnswerRecord) {
        let model = self.remember_model(&answer.model);
        let stored = StoredMessage::new(
            answer.at,
            model,
            answer.speed,
            answer.usage,
            answer.reported_cost,
            answer.started.map(|at| at.timestamp_millis()),
            answer.completed.map(|at| at.timestamp_millis()),
        );
        self.answer_lanes
            .entry(answer.lane)
            .or_default()
            .put(key_hash(&answer.key), stored);
    }

    fn reset_lane(&mut self, lane: Lane) {
        self.answer_lanes.remove(&lane);
        match lane {
            Lane::Main => {
                self.title = None;
                self.cwd = None;
                self.model = None;
                self.turn = TurnState::default();
            }
            other => {
                if let Lane::Child(child) = &other {
                    self.sub_session_answers.remove(child);
                }
                self.side_turns.remove(&other);
                self.lane_models.remove(&other);
                self.lane_titles.remove(&other);
                self.lane_totals.remove(&other);
            }
        }
    }
}

fn restarted_turn(at: DateTime<Utc>) -> TurnState {
    let mut turn = TurnState::default();
    turn.apply(TurnEvent::Open(at));
    turn
}

#[cfg(test)]
mod tests;
