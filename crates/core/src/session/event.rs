use chrono::{DateTime, Utc};

use super::message::StoredMessage;
use super::{Session, unpriced_totals};
use crate::pricing::{Speed, TokenUsage};
use crate::turn::{TurnEvent, TurnState};

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Lane {
    Main,
    Side(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct SessionTotals {
    pub model: Option<String>,
    pub reported_cost: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AnswerRecord {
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
        held: bool,
    },
    Answer(AnswerRecord),
}

impl Session {
    pub fn apply_event(&mut self, event: SessionEvent) {
        match event {
            SessionEvent::Cwd(cwd) => self.cwd = Some(cwd),
            SessionEvent::Title {
                lane: Lane::Main,
                title,
            } => self.title = Some(title),
            SessionEvent::Title {
                lane: Lane::Side(child),
                title,
            } => {
                self.child_titles.insert(child, title);
            }
            SessionEvent::Totals {
                lane: Lane::Main,
                totals,
            } => self.totals = Some(totals.unwrap_or_else(unpriced_totals)),
            SessionEvent::Totals {
                lane: Lane::Side(child),
                totals,
            } => {
                self.children
                    .insert(child, totals.unwrap_or_else(unpriced_totals));
            }
            SessionEvent::Turn { lane, event } => self.lane_turn(&lane).apply(event),
            SessionEvent::RestartTurn {
                lane: Lane::Main,
                at,
            } => self.turn = restarted_turn(at),
            SessionEvent::RestartTurn {
                lane: Lane::Side(child),
                at,
            } => {
                self.side_turns.insert(child, restarted_turn(at));
            }
            SessionEvent::Hold { lane, held } => self.lane_turn(&lane).hold(held),
            SessionEvent::Answer(answer) => self.store_answer(answer),
        }
    }

    pub fn apply_events(&mut self, events: impl IntoIterator<Item = SessionEvent>) {
        for event in events {
            self.apply_event(event);
        }
    }

    fn lane_turn(&mut self, lane: &Lane) -> &mut TurnState {
        match lane {
            Lane::Main => &mut self.turn,
            Lane::Side(child) => self.side_turn(child),
        }
    }

    fn store_answer(&mut self, answer: AnswerRecord) {
        let model = self.remember_model(&answer.model);
        self.model = Some(answer.model);
        let stored = StoredMessage::new(
            answer.at,
            model,
            answer.speed,
            answer.usage,
            answer.reported_cost,
            answer.started.map(|at| at.timestamp_millis()),
            answer.completed.map(|at| at.timestamp_millis()),
        );
        self.answers.insert(answer.key, stored);
    }
}

fn restarted_turn(at: DateTime<Utc>) -> TurnState {
    let mut turn = TurnState::default();
    turn.apply(TurnEvent::Open(at));
    turn
}

#[cfg(test)]
mod tests;
