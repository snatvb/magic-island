use std::collections::{BTreeMap, VecDeque};

use chrono::{DateTime, Utc};

use super::record::{AssistantMessage, ClaudeLine, ClaudeRecord};
use magic_island_core::session::{AnswerRecord, Lane, SessionEvent};
use magic_island_core::turn::TurnEvent;

const DEDUP_WINDOW: usize = 16;
pub(crate) const SYNTHETIC_MODEL: &str = "<synthetic>";
const TURN_CLOSERS: [&str; 4] = ["end_turn", "stop_sequence", "max_tokens", "refusal"];

#[derive(Debug, Default)]
pub struct SessionLog {
    next_key: u64,
    cwd_known: bool,
    lanes: BTreeMap<Lane, LaneLog>,
}

#[derive(Debug, Default)]
struct LaneLog {
    window: VecDeque<WindowEntry>,
    last_record_at: Option<DateTime<Utc>>,
}

#[derive(Debug)]
struct WindowEntry {
    message_id: String,
    request_id: String,
    record: AnswerRecord,
}

impl WindowEntry {
    fn same_key(&self, message_id: &str, request_id: &str) -> bool {
        self.message_id == message_id && self.request_id == request_id
    }
}

impl SessionLog {
    pub fn events(&mut self, lane: &Lane, line: ClaudeLine) -> Vec<SessionEvent> {
        let mut events = self.cwd_events(lane, line.cwd);
        let touched = record_at(&line.record);
        if *lane != Lane::Main
            && let Some(at) = touched
        {
            events.push(turn(Lane::Main, TurnEvent::Touch(at)));
        }
        match line.record {
            ClaudeRecord::Prompt { at } | ClaudeRecord::ToolResult { at } => {
                events.push(turn(lane.clone(), TurnEvent::Open(at)));
            }
            ClaudeRecord::Interrupt { at } => {
                events.push(turn(lane.clone(), TurnEvent::Close(at)));
            }
            ClaudeRecord::Assistant(message) => self.assistant_events(lane, message, &mut events),
            ClaudeRecord::Title(title) => {
                if *lane == Lane::Main {
                    events.push(SessionEvent::Title {
                        lane: Lane::Main,
                        title,
                    });
                }
            }
            ClaudeRecord::Ignored { at } => {
                if let Some(at) = at {
                    events.push(turn(lane.clone(), TurnEvent::Touch(at)));
                }
            }
        }
        if let Some(at) = touched {
            self.lane_mut(lane).last_record_at = Some(at);
        }
        events
    }

    pub fn reset(&mut self, lane: &Lane) -> SessionEvent {
        self.lanes.remove(lane);
        if *lane == Lane::Main {
            self.cwd_known = false;
        }
        SessionEvent::ResetLane(lane.clone())
    }

    fn cwd_events(&mut self, lane: &Lane, cwd: Option<String>) -> Vec<SessionEvent> {
        if *lane != Lane::Main || self.cwd_known {
            return Vec::new();
        }
        match cwd.filter(|cwd| !cwd.is_empty()) {
            Some(cwd) => {
                self.cwd_known = true;
                vec![SessionEvent::Cwd(cwd)]
            }
            None => Vec::new(),
        }
    }

    fn assistant_events(
        &mut self,
        lane: &Lane,
        message: AssistantMessage,
        events: &mut Vec<SessionEvent>,
    ) {
        let (record, merged) = self.answer_for(lane, &message);
        events.push(SessionEvent::Answer(record));
        events.push(turn(lane.clone(), assistant_event(&message, merged)));
        if message.model != SYNTHETIC_MODEL {
            events.push(SessionEvent::Model {
                lane: lane.clone(),
                model: message.model,
            });
        }
    }

    fn answer_for(&mut self, lane: &Lane, message: &AssistantMessage) -> (AnswerRecord, bool) {
        let request_id = message.request_id.clone().unwrap_or_default();
        let log = self.lanes.entry(lane.clone()).or_default();
        let position = log
            .window
            .iter()
            .position(|entry| entry.same_key(&message.message_id, &request_id));
        if let Some(position) = position {
            let mut entry = log
                .window
                .remove(position)
                .expect("position comes from the same window");
            entry.record.usage = entry.record.usage.max_each(message.usage);
            entry.record.completed = entry.record.completed.max(Some(message.at));
            let record = entry.record.clone();
            log.window.push_front(entry);
            return (record, true);
        }
        let key = self.next_key.to_string();
        self.next_key += 1;
        let record = AnswerRecord {
            lane: lane.clone(),
            key,
            at: message.at,
            model: message.model.clone(),
            speed: message.speed,
            usage: message.usage,
            reported_cost: None,
            started: log.last_record_at,
            completed: Some(message.at),
        };
        log.window.push_front(WindowEntry {
            message_id: message.message_id.clone(),
            request_id,
            record: record.clone(),
        });
        if log.window.len() > DEDUP_WINDOW {
            log.window.pop_back();
        }
        (record, false)
    }

    pub fn shrink_to_fit(&mut self) {
        for lane in self.lanes.values_mut() {
            lane.window.shrink_to_fit();
        }
    }

    fn lane_mut(&mut self, lane: &Lane) -> &mut LaneLog {
        self.lanes.entry(lane.clone()).or_default()
    }
}

fn turn(lane: Lane, event: TurnEvent) -> SessionEvent {
    SessionEvent::Turn { lane, event }
}

fn assistant_event(message: &AssistantMessage, merged: bool) -> TurnEvent {
    let closing = TURN_CLOSERS
        .iter()
        .any(|reason| message.stop_reason.as_deref() == Some(reason));
    if closing {
        TurnEvent::Close(message.at)
    } else if merged {
        TurnEvent::Touch(message.at)
    } else {
        TurnEvent::Open(message.at)
    }
}

fn record_at(record: &ClaudeRecord) -> Option<DateTime<Utc>> {
    match record {
        ClaudeRecord::Prompt { at }
        | ClaudeRecord::ToolResult { at }
        | ClaudeRecord::Interrupt { at } => Some(*at),
        ClaudeRecord::Assistant(message) => Some(message.at),
        ClaudeRecord::Title(_) => None,
        ClaudeRecord::Ignored { at } => *at,
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod session_tests;
