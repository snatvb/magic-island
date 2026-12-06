use std::collections::BTreeMap;

use chrono::{DateTime, Utc};

use crate::pricing::{Speed, TokenUsage};
use crate::session::{AnswerRecord, Lane, SessionEvent};
use crate::turn::TurnEvent;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Step {
    Prompt { at: DateTime<Utc> },
    Interrupt { at: DateTime<Utc> },
    Touch { at: DateTime<Utc> },
    Title(String),
    Reply(Reply),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Reply {
    pub(crate) at: DateTime<Utc>,
    pub(crate) key: String,
    pub(crate) model: String,
    pub(crate) closes: bool,
    pub(crate) usage: TokenUsage,
    pub(crate) speed: Speed,
}

#[derive(Debug, Default)]
pub(crate) struct Script {
    lanes: BTreeMap<Lane, LaneScript>,
}

#[derive(Debug, Default)]
struct LaneScript {
    last_at: Option<DateTime<Utc>>,
    answers: BTreeMap<String, AnswerRecord>,
}

impl Script {
    pub(crate) fn events(&mut self, lane: &Lane, step: Step) -> Vec<SessionEvent> {
        let at = step_at(&step);
        let mut events = Vec::new();
        if *lane != Lane::Main
            && let Some(at) = at
        {
            events.push(turn(Lane::Main, TurnEvent::Touch(at)));
        }
        match step {
            Step::Prompt { at } => events.push(turn(lane.clone(), TurnEvent::Open(at))),
            Step::Interrupt { at } => events.push(turn(lane.clone(), TurnEvent::Close(at))),
            Step::Touch { at } => events.push(turn(lane.clone(), TurnEvent::Touch(at))),
            Step::Title(title) => {
                if *lane == Lane::Main {
                    events.push(SessionEvent::Title {
                        lane: Lane::Main,
                        title,
                    });
                }
            }
            Step::Reply(reply) => events.extend(self.reply_events(lane, reply)),
        }
        if let Some(at) = at {
            self.lanes.entry(lane.clone()).or_default().last_at = Some(at);
        }
        events
    }

    fn reply_events(&mut self, lane: &Lane, reply: Reply) -> Vec<SessionEvent> {
        let (record, seen) = self
            .lanes
            .entry(lane.clone())
            .or_default()
            .answer(lane, &reply);
        let closing_turn = reply_turn(&reply, seen);
        vec![
            SessionEvent::Answer(record),
            turn(lane.clone(), closing_turn),
            SessionEvent::Model {
                lane: lane.clone(),
                model: reply.model,
            },
        ]
    }
}

impl LaneScript {
    fn answer(&mut self, lane: &Lane, reply: &Reply) -> (AnswerRecord, bool) {
        match self.answers.get_mut(&reply.key) {
            Some(record) => {
                record.usage = record.usage.max_each(reply.usage);
                record.completed = record.completed.max(Some(reply.at));
                (record.clone(), true)
            }
            None => {
                let record = AnswerRecord {
                    lane: lane.clone(),
                    key: reply.key.clone(),
                    at: reply.at,
                    model: reply.model.clone(),
                    speed: reply.speed,
                    usage: reply.usage,
                    reported_cost: None,
                    started: self.last_at,
                    completed: Some(reply.at),
                };
                self.answers.insert(reply.key.clone(), record.clone());
                (record, false)
            }
        }
    }
}

pub(crate) fn reported_events(answer: AnswerRecord, child: Option<&str>) -> Vec<SessionEvent> {
    let at = answer.at;
    let model = answer.model.clone();
    let mut events = vec![
        SessionEvent::Answer(answer),
        SessionEvent::Model {
            lane: Lane::Main,
            model,
        },
        turn(Lane::Main, TurnEvent::Touch(at)),
    ];
    if let Some(child) = child {
        events.push(turn(Lane::Child(child.to_string()), TurnEvent::Touch(at)));
    }
    events
}

fn turn(lane: Lane, event: TurnEvent) -> SessionEvent {
    SessionEvent::Turn { lane, event }
}

fn step_at(step: &Step) -> Option<DateTime<Utc>> {
    match step {
        Step::Prompt { at } | Step::Interrupt { at } | Step::Touch { at } => Some(*at),
        Step::Reply(reply) => Some(reply.at),
        Step::Title(_) => None,
    }
}

fn reply_turn(reply: &Reply, seen: bool) -> TurnEvent {
    if reply.closes {
        TurnEvent::Close(reply.at)
    } else if seen {
        TurnEvent::Touch(reply.at)
    } else {
        TurnEvent::Open(reply.at)
    }
}

#[cfg(test)]
mod tests;
