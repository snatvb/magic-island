use std::collections::{BTreeMap, VecDeque};

use chrono::{DateTime, Utc};

use super::record::{AssistantMessage, ClaudeLine, ClaudeRecord, TaskChanges};
use crate::store::response_key;
use background::BackgroundTasks;
use magic_island_domain::session::{AnswerRecord, Lane, SessionEvent};
use magic_island_domain::turn::TurnEvent;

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
    background: BackgroundTasks,
}

#[derive(Debug)]
struct WindowEntry {
    key: u64,
    record: AnswerRecord,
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
        events.extend(self.task_events(lane, line.tasks, touched));
        match line.record {
            ClaudeRecord::Prompt { at } | ClaudeRecord::ToolResult { at } => {
                self.lane_mut(lane).background.stop_waiting();
                events.push(turn(lane.clone(), TurnEvent::Open(at)));
            }
            ClaudeRecord::Interrupt { at } => {
                self.lane_mut(lane).background.stop_waiting();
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

    fn task_events(
        &mut self,
        lane: &Lane,
        changes: TaskChanges,
        at: Option<DateTime<Utc>>,
    ) -> Vec<SessionEvent> {
        let log = self.lane_mut(lane);
        let update = log.background.update(changes, at, log.last_record_at);
        let mut events = Vec::new();
        if update.wait_over
            && let Some(at) = at
        {
            events.push(turn(lane.clone(), TurnEvent::Close(at)));
        }
        if let Some(quiet_limit) = update.hold {
            events.push(SessionEvent::Hold {
                lane: lane.clone(),
                quiet_limit,
            });
        }
        events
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
        let turn_event = match assistant_event(&message, merged) {
            TurnEvent::Close(at) if self.lane_mut(lane).background.end_turn() => {
                TurnEvent::Touch(at)
            }
            event => event,
        };
        events.push(turn(lane.clone(), turn_event));
        if message.model != SYNTHETIC_MODEL {
            events.push(SessionEvent::Model {
                lane: lane.clone(),
                model: message.model,
            });
        }
    }

    fn answer_for(&mut self, lane: &Lane, message: &AssistantMessage) -> (AnswerRecord, bool) {
        let key = response_key(&message.message_id, message.request_id.as_deref());
        let log = self.lanes.entry(lane.clone()).or_default();
        let position = log.window.iter().position(|entry| entry.key == key);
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
        let record_key = self.next_key.to_string();
        self.next_key += 1;
        let record = AnswerRecord {
            lane: lane.clone(),
            key: record_key,
            at: message.at,
            model: message.model.clone(),
            speed: message.speed,
            usage: message.usage,
            reported_cost: None,
            started: log.last_record_at,
            completed: Some(message.at),
        };
        log.window.push_front(WindowEntry {
            key,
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

mod background;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod session_tests;
