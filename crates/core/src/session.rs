use std::collections::{BTreeMap, BTreeSet, VecDeque};

use chrono::{DateTime, Utc};

use crate::claude::record::{AssistantMessage, ClaudeLine, ClaudeRecord};
use crate::pricing::{PriceLookup, PriceTable, Speed, TokenUsage};
use crate::turn::{TurnEvent, TurnState};

mod answers;
mod event;
mod message;

use answers::AnswerLane;
pub use event::*;
use message::*;

const DEDUP_WINDOW: usize = 16;
const SYNTHETIC_MODEL: &str = "<synthetic>";
const ID_NAME_PREFIX: usize = 8;
const SUB_SESSION_NAME: &str = "sub-session";
const TURN_CLOSERS: [&str; 4] = ["end_turn", "stop_sequence", "max_tokens", "refusal"];

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Claude,
    OpenCode,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Stream {
    Main,
    Subagent(String),
}

impl Stream {
    fn lane(&self) -> Lane {
        match self {
            Stream::Main => Lane::Main,
            Stream::Subagent(name) => Lane::Subagent(name.clone()),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AnswerSpeed {
    pub output_tokens: u64,
    pub answer_ms: i64,
}

impl AnswerSpeed {
    pub fn joined(&self, other: &AnswerSpeed) -> AnswerSpeed {
        AnswerSpeed {
            output_tokens: self.output_tokens + other.output_tokens,
            answer_ms: self.answer_ms + other.answer_ms,
        }
    }

    pub fn tokens_per_second(&self) -> Option<f64> {
        (self.answer_ms > 0).then_some(self.output_tokens as f64 * 1_000.0 / self.answer_ms as f64)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Answer<'a> {
    pub provider: Provider,
    pub model: &'a str,
    pub speed: Speed,
    pub usage: &'a TokenUsage,
    pub reported: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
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

#[derive(Debug, Default)]
struct ClaudeLane {
    window: VecDeque<WindowEntry>,
    last_record_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SubagentMeta {
    pub description: Option<String>,
    pub model: Option<String>,
    pub finished: bool,
}

pub struct SubagentRunning<'a> {
    pub agent: &'a str,
    pub name: String,
    pub model: Option<&'a str>,
    pub running_since: DateTime<Utc>,
    pub last_activity: Option<DateTime<Utc>>,
}

#[derive(Debug)]
pub struct Session {
    provider: Provider,
    id: String,
    title: Option<String>,
    cwd: Option<String>,
    model: Option<String>,
    turn: TurnState,
    side_turns: BTreeMap<Lane, TurnState>,
    subagent_meta: BTreeMap<String, SubagentMeta>,
    answer_lanes: BTreeMap<Lane, AnswerLane>,
    totals: Option<SessionTotals>,
    lane_titles: BTreeMap<Lane, String>,
    lane_totals: BTreeMap<Lane, SessionTotals>,
    lane_models: BTreeMap<Lane, String>,
    model_ids: Vec<String>,
    model_indexes: BTreeMap<String, u32>,
    claude_lanes: BTreeMap<Lane, ClaudeLane>,
    claude_next_key: u64,
    hidden: bool,
}

impl Session {
    pub fn new(provider: Provider, id: String) -> Session {
        Session {
            provider,
            id,
            title: None,
            cwd: None,
            model: None,
            turn: TurnState::default(),
            side_turns: BTreeMap::new(),
            subagent_meta: BTreeMap::new(),
            answer_lanes: BTreeMap::new(),
            totals: None,
            lane_titles: BTreeMap::new(),
            lane_totals: BTreeMap::new(),
            lane_models: BTreeMap::new(),
            model_ids: Vec::new(),
            model_indexes: BTreeMap::new(),
            claude_lanes: BTreeMap::new(),
            claude_next_key: 0,
            hidden: false,
        }
    }

    pub fn apply(&mut self, stream: &Stream, line: ClaudeLine) {
        let lane = stream.lane();
        if lane == Lane::Main
            && self.cwd.is_none()
            && let Some(cwd) = line.cwd.filter(|cwd| !cwd.is_empty())
        {
            self.apply_event(SessionEvent::Cwd(cwd));
        }
        let touched = record_at(&line.record);
        if lane != Lane::Main
            && let Some(at) = touched
        {
            self.turn.apply(TurnEvent::Touch(at));
        }
        match line.record {
            ClaudeRecord::Prompt { at } | ClaudeRecord::ToolResult { at } => {
                self.lane_turn(&lane).apply(TurnEvent::Open(at));
            }
            ClaudeRecord::Interrupt { at } => {
                self.lane_turn(&lane).apply(TurnEvent::Close(at));
            }
            ClaudeRecord::Assistant(message) => {
                let merged = self.count_message(&lane, &message);
                self.lane_turn(&lane)
                    .apply(assistant_event(&message, merged));
                if message.model != SYNTHETIC_MODEL {
                    self.apply_event(SessionEvent::Model {
                        lane: lane.clone(),
                        model: message.model,
                    });
                }
            }
            ClaudeRecord::Title(title) => {
                if lane == Lane::Main {
                    self.apply_event(SessionEvent::Title {
                        lane: Lane::Main,
                        title,
                    });
                }
            }
            ClaudeRecord::Ignored { at } => {
                if let Some(at) = at {
                    self.lane_turn(&lane).apply(TurnEvent::Touch(at));
                }
            }
        }
        if let Some(at) = touched {
            self.claude_lane(&lane).last_record_at = Some(at);
        }
    }

    pub fn provider(&self) -> Provider {
        self.provider
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn hidden(&self) -> bool {
        self.hidden
    }

    pub(crate) fn set_hidden(&mut self) {
        self.hidden = true;
    }

    pub fn name(&self) -> String {
        if let Some(title) = &self.title {
            return title.clone();
        }
        if let Some(leaf) = self.cwd.as_deref().and_then(last_path_component) {
            return leaf.to_string();
        }
        self.id.chars().take(ID_NAME_PREFIX).collect()
    }

    pub fn model(&self) -> Option<&str> {
        self.model.as_deref()
    }

    pub fn turn(&self) -> &TurnState {
        &self.turn
    }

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

    pub fn running_subagents(&self, now: DateTime<Utc>) -> Vec<SubagentRunning<'_>> {
        self.side_turns
            .iter()
            .filter_map(|(lane, turn)| self.subagent_run(lane, turn, now))
            .collect()
    }

    fn subagent_run<'a>(
        &'a self,
        lane: &'a Lane,
        turn: &TurnState,
        now: DateTime<Utc>,
    ) -> Option<SubagentRunning<'a>> {
        let Lane::Subagent(agent) = lane else {
            return None;
        };
        let meta = self.subagent_meta.get(agent);
        if meta.is_some_and(|meta| meta.finished) {
            return None;
        }
        let running_since = turn.running_since(now)?;
        let name = meta
            .and_then(|meta| meta.description.as_deref())
            .filter(|description| !description.is_empty())
            .unwrap_or("subagent")
            .to_string();
        Some(SubagentRunning {
            agent,
            name,
            model: self
                .lane_models
                .get(lane)
                .map(String::as_str)
                .or_else(|| meta.and_then(|meta| meta.model.as_deref())),
            running_since,
            last_activity: turn.last_activity(),
        })
    }

    pub fn running_sub_sessions(&self, now: DateTime<Utc>) -> Vec<SubagentRunning<'_>> {
        self.side_turns
            .iter()
            .filter_map(|(lane, turn)| self.sub_session_run(lane, turn, now))
            .collect()
    }

    fn sub_session_run<'a>(
        &'a self,
        lane: &'a Lane,
        turn: &TurnState,
        now: DateTime<Utc>,
    ) -> Option<SubagentRunning<'a>> {
        let Lane::Child(id) = lane else {
            return None;
        };
        Some(SubagentRunning {
            agent: id,
            name: self
                .lane_titles
                .get(lane)
                .cloned()
                .unwrap_or_else(|| SUB_SESSION_NAME.to_string()),
            model: self
                .lane_totals
                .get(lane)
                .and_then(|totals| totals.model.as_deref()),
            running_since: turn.running_since(now)?,
            last_activity: turn.last_activity(),
        })
    }

    pub fn sub_session_cost(&self, child: &str) -> f64 {
        self.lane_totals
            .get(&Lane::Child(child.to_string()))
            .map_or(0.0, |totals| totals.reported_cost)
    }

    pub fn set_subagent_meta(&mut self, agent: &str, meta: SubagentMeta) -> bool {
        if self
            .subagent_meta
            .get(agent)
            .is_some_and(|existing| *existing == meta)
        {
            return false;
        }
        self.subagent_meta.insert(agent.to_string(), meta);
        true
    }

    pub fn subagent_meta(&self, agent: &str) -> Option<&SubagentMeta> {
        self.subagent_meta.get(agent)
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

    pub fn cost_total(&self, prices: &PriceTable) -> f64 {
        self.agent_total()
            .unwrap_or_else(|| self.total_between(prices, |_| true))
    }

    fn agent_total(&self) -> Option<f64> {
        if self.totals.is_none() && self.lane_totals.is_empty() {
            return None;
        }
        self.all_totals()
            .map(|totals| (totals.reported_cost > 0.0).then_some(totals.reported_cost))
            .sum()
    }

    pub fn cost_between(&self, prices: &PriceTable, from: DateTime<Utc>, to: DateTime<Utc>) -> f64 {
        let (from, to) = (from.timestamp(), to.timestamp());
        self.total_between(prices, |at| at >= from && at < to)
    }

    pub fn answers_between(
        &self,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
    ) -> impl Iterator<Item = Answer<'_>> {
        let (from, to) = (from.timestamp(), to.timestamp());
        self.stored_messages()
            .filter(move |message| message.at >= from && message.at < to)
            .map(|message| Answer {
                provider: self.provider,
                model: &self.model_ids[message.model as usize],
                speed: message.speed,
                usage: &message.usage,
                reported: message.reported_cost(),
            })
    }

    pub fn answer_speed_between(&self, from: DateTime<Utc>, to: DateTime<Utc>) -> AnswerSpeed {
        let (from, to) = (from.timestamp_millis(), to.timestamp_millis());
        answer_speed_over(self.stored_messages(), from, to)
    }

    pub fn own_answer_speed(&self, from: DateTime<Utc>, to: DateTime<Utc>) -> AnswerSpeed {
        let (from, to) = (from.timestamp_millis(), to.timestamp_millis());
        answer_speed_over(self.lane_messages(Lane::Main), from, to)
    }

    pub fn subagent_answer_speed(
        &self,
        agent: &str,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
    ) -> AnswerSpeed {
        let (from, to) = (from.timestamp_millis(), to.timestamp_millis());
        answer_speed_over(
            self.lane_messages(Lane::Subagent(agent.to_string())),
            from,
            to,
        )
    }

    pub fn subagent_cost(&self, agent: &str, prices: &PriceTable) -> f64 {
        self.lane_messages(Lane::Subagent(agent.to_string()))
            .map(|message| self.message_cost(prices, message))
            .sum()
    }

    pub fn overlap_weighted_output_tokens_between(
        &self,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
    ) -> f64 {
        let (from, to) = (from.timestamp_millis(), to.timestamp_millis());
        self.stored_messages()
            .map(|message| message.window_output(from, to))
            .sum()
    }

    pub fn cost_by_model_between(
        &self,
        prices: &PriceTable,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
    ) -> Vec<(String, f64)> {
        let (from, to) = (from.timestamp(), to.timestamp());
        self.costs_by_model(prices, |at| at >= from && at < to)
            .into_iter()
            .map(|(model, usd)| (model.to_string(), usd))
            .collect()
    }

    pub fn tokens_by_model_between(
        &self,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
    ) -> Vec<(String, u64)> {
        let (from, to) = (from.timestamp(), to.timestamp());
        let mut totals: BTreeMap<&str, u64> = BTreeMap::new();
        for message in self
            .stored_messages()
            .filter(|message| message.at >= from && message.at < to)
        {
            let model = self.model_ids[message.model as usize].as_str();
            *totals.entry(model).or_default() += message.usage.work_tokens();
        }
        totals
            .into_iter()
            .map(|(model, tokens)| (model.to_string(), tokens))
            .collect()
    }

    pub fn models_seen(&self) -> BTreeSet<String> {
        self.stored_messages()
            .map(|message| self.model_ids[message.model as usize].clone())
            .chain(self.all_totals().filter_map(|totals| totals.model.clone()))
            .collect()
    }

    pub fn reported_models(&self, memory_floor: DateTime<Utc>) -> BTreeSet<String> {
        self.stored_messages()
            .filter(|message| message.at >= memory_floor.timestamp())
            .filter(|message| message.cost.agent_priced())
            .map(|message| self.model_ids[message.model as usize].clone())
            .chain(
                self.all_totals()
                    .filter(|totals| totals.reported_cost > 0.0)
                    .filter_map(|totals| totals.model.clone()),
            )
            .collect()
    }

    pub fn unpriced_models(
        &self,
        prices: &PriceTable,
        memory_floor: DateTime<Utc>,
    ) -> BTreeSet<String> {
        self.stored_messages()
            .filter(|message| message.at >= memory_floor.timestamp())
            .filter(|message| {
                message.reported_cost().is_none()
                    && prices.lookup(&self.model_ids[message.model as usize], &message.usage)
                        == PriceLookup::Unknown
            })
            .map(|message| self.model_ids[message.model as usize].clone())
            .collect()
    }

    pub fn message_count(&self) -> usize {
        self.stored_messages().count()
    }

    pub fn reset_stream(&mut self, stream: &Stream) {
        self.apply_event(SessionEvent::ResetLane(stream.lane()));
    }

    fn claude_lane(&mut self, lane: &Lane) -> &mut ClaudeLane {
        self.claude_lanes.entry(lane.clone()).or_default()
    }

    fn count_message(&mut self, lane: &Lane, message: &AssistantMessage) -> bool {
        let request_id = message.request_id.clone().unwrap_or_default();
        let position = self
            .claude_lane(lane)
            .window
            .iter()
            .position(|entry| entry.same_key(&message.message_id, &request_id));
        if let Some(position) = position {
            let mut entry = self
                .claude_lane(lane)
                .window
                .remove(position)
                .expect("position comes from the same window");
            entry.record.usage = entry.record.usage.max_each(message.usage);
            entry.record.completed = entry.record.completed.max(Some(message.at));
            self.store_answer(entry.record.clone());
            self.claude_lane(lane).window.push_front(entry);
            return true;
        }
        let key = self.claude_next_key.to_string();
        self.claude_next_key += 1;
        let record = AnswerRecord {
            lane: lane.clone(),
            key,
            at: message.at,
            model: message.model.clone(),
            speed: message.speed,
            usage: message.usage,
            reported_cost: None,
            started: self.claude_lane(lane).last_record_at,
            completed: Some(message.at),
        };
        self.store_answer(record.clone());
        let window = &mut self.claude_lane(lane).window;
        window.push_front(WindowEntry {
            message_id: message.message_id.clone(),
            request_id,
            record,
        });
        if window.len() > DEDUP_WINDOW {
            window.pop_back();
        }
        false
    }

    fn remember_model(&mut self, model: &str) -> u32 {
        if let Some(index) = self.model_indexes.get(model) {
            return *index;
        }
        let index = self.model_ids.len() as u32;
        self.model_ids.push(model.to_string());
        self.model_indexes.insert(model.to_string(), index);
        index
    }

    pub(crate) fn forget_answers_before(&mut self, before: DateTime<Utc>) {
        let before = before.timestamp();
        for lane in self.answer_lanes.values_mut() {
            lane.forget_before(before);
        }
    }

    fn all_totals(&self) -> impl Iterator<Item = &SessionTotals> {
        self.totals.iter().chain(self.lane_totals.values())
    }

    fn stored_messages(&self) -> impl Iterator<Item = &StoredMessage> {
        self.answer_lanes.values().flat_map(AnswerLane::messages)
    }

    fn lane_messages(&self, lane: Lane) -> impl Iterator<Item = &StoredMessage> {
        self.answer_lanes
            .get(&lane)
            .into_iter()
            .flat_map(AnswerLane::messages)
    }

    fn total_between(&self, prices: &PriceTable, within: impl Fn(i64) -> bool) -> f64 {
        self.costs_by_model(prices, within)
            .into_iter()
            .map(|(_, usd)| usd)
            .sum()
    }

    fn message_cost(&self, prices: &PriceTable, message: &StoredMessage) -> f64 {
        prices
            .cost_with_report(
                &self.model_ids[message.model as usize],
                &message.usage,
                message.speed,
                message.reported_cost(),
            )
            .unwrap_or_default()
    }

    fn costs_by_model(
        &self,
        prices: &PriceTable,
        within: impl Fn(i64) -> bool,
    ) -> Vec<(&str, f64)> {
        let mut totals: BTreeMap<&str, f64> = BTreeMap::new();
        for message in self.stored_messages().filter(|message| within(message.at)) {
            let model = self.model_ids[message.model as usize].as_str();
            let cost = self.message_cost(prices, message);
            *totals.entry(model).or_default() += cost;
        }
        totals.into_iter().collect()
    }

    pub(crate) fn absorb(&mut self, child: &Session) {
        if let Some(lane) = child.answer_lanes.get(&Lane::Main) {
            for (hash, stored) in lane.in_order() {
                let name = &child.model_ids[stored.model as usize];
                let model = self.remember_model(name);
                self.answer_lanes
                    .entry(Lane::Main)
                    .or_default()
                    .put(hash, StoredMessage { model, ..stored });
            }
        }
        self.side_turns
            .insert(Lane::Child(child.id.clone()), child.turn);
        if let Some(title) = child.title.as_deref() {
            self.apply_event(SessionEvent::Title {
                lane: Lane::Child(child.id.clone()),
                title: title.to_string(),
            });
        }
    }
}

fn unpriced_totals() -> SessionTotals {
    SessionTotals {
        model: None,
        reported_cost: 0.0,
    }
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

fn last_path_component(cwd: &str) -> Option<&str> {
    cwd.split(['\\', '/']).rfind(|part| !part.is_empty())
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
