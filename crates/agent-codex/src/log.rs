use std::collections::BTreeMap;

use chrono::{DateTime, Utc};

use super::record::CodexRecord;
use magic_island_core::pricing::{Speed, TokenUsage};
use magic_island_core::session::{AnswerRecord, Lane, SessionEvent};
use magic_island_core::turn::TurnEvent;

#[derive(Debug, Default)]
pub struct CodexLog {
    lanes: BTreeMap<Lane, LaneLog>,
}

#[derive(Debug, Default)]
struct LaneLog {
    context: Option<TurnContext>,
    last_input: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug)]
struct TurnContext {
    model: String,
    speed: Speed,
}

impl CodexLog {
    pub fn events(&mut self, lane: &Lane, record: CodexRecord) -> Vec<SessionEvent> {
        let mut events: Vec<SessionEvent> = waiting_main_touch(lane, &record).into_iter().collect();
        events.extend(self.record_events(lane, record));
        events
    }

    fn record_events(&mut self, lane: &Lane, record: CodexRecord) -> Vec<SessionEvent> {
        match record {
            CodexRecord::Meta(meta) => main_cwd(lane, meta.cwd),
            CodexRecord::TurnContext { model, speed, .. } => self.turn_context(lane, model, speed),
            CodexRecord::TaskStarted { at } => {
                self.note_input(lane, at);
                vec![turn(lane, TurnEvent::Open(at))]
            }
            CodexRecord::TaskEnded { at } => vec![turn(lane, TurnEvent::Close(at))],
            CodexRecord::Input { at } => {
                self.note_input(lane, at);
                vec![turn(lane, TurnEvent::Touch(at))]
            }
            CodexRecord::Usage {
                at,
                response_id,
                usage,
            } => self.usage(lane, at, response_id, usage),
            CodexRecord::Ignored => Vec::new(),
        }
    }

    pub fn reset(&mut self, lane: &Lane) -> SessionEvent {
        self.lanes.remove(lane);
        SessionEvent::ResetLane(lane.clone())
    }

    fn lane_mut(&mut self, lane: &Lane) -> &mut LaneLog {
        self.lanes.entry(lane.clone()).or_default()
    }

    fn turn_context(&mut self, lane: &Lane, model: String, speed: Speed) -> Vec<SessionEvent> {
        self.lane_mut(lane).context = Some(TurnContext {
            model: model.clone(),
            speed,
        });
        vec![SessionEvent::Model {
            lane: lane.clone(),
            model,
        }]
    }

    fn note_input(&mut self, lane: &Lane, at: DateTime<Utc>) {
        self.lane_mut(lane).last_input = Some(at);
    }

    fn usage(
        &mut self,
        lane: &Lane,
        at: DateTime<Utc>,
        response_id: String,
        usage: TokenUsage,
    ) -> Vec<SessionEvent> {
        let touch = turn(lane, TurnEvent::Touch(at));
        let state = self.lane_mut(lane);
        let Some(context) = state.context.clone() else {
            return vec![touch];
        };
        let answer = AnswerRecord {
            lane: lane.clone(),
            key: response_id,
            at,
            model: context.model,
            speed: context.speed,
            usage,
            reported_cost: None,
            started: state.last_input.filter(|input| *input <= at),
            completed: Some(at),
        };
        vec![SessionEvent::Answer(answer), touch]
    }
}

fn waiting_main_touch(lane: &Lane, record: &CodexRecord) -> Option<SessionEvent> {
    if *lane == Lane::Main {
        return None;
    }
    let at = record_at(record)?;
    Some(turn(&Lane::Main, TurnEvent::Touch(at)))
}

fn record_at(record: &CodexRecord) -> Option<DateTime<Utc>> {
    match record {
        CodexRecord::TurnContext { at, .. }
        | CodexRecord::TaskStarted { at }
        | CodexRecord::TaskEnded { at }
        | CodexRecord::Input { at }
        | CodexRecord::Usage { at, .. } => Some(*at),
        CodexRecord::Meta(_) | CodexRecord::Ignored => None,
    }
}

fn main_cwd(lane: &Lane, cwd: Option<String>) -> Vec<SessionEvent> {
    match (lane, cwd) {
        (Lane::Main, Some(cwd)) => vec![SessionEvent::Cwd(cwd)],
        _ => Vec::new(),
    }
}

fn turn(lane: &Lane, event: TurnEvent) -> SessionEvent {
    SessionEvent::Turn {
        lane: lane.clone(),
        event,
    }
}

#[cfg(test)]
mod tests;
