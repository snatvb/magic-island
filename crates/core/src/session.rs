use std::collections::{BTreeMap, BTreeSet, VecDeque};

use chrono::{DateTime, Utc};

use crate::claude::record::{AssistantMessage, ClaudeLine, ClaudeRecord};
use crate::opencode::{OpenCodeAnswer, SessionTotals};
use crate::pricing::{PriceLookup, PriceTable, Speed, TokenUsage};
use crate::turn::{TurnEvent, TurnState};

const DEDUP_WINDOW: usize = 16;
const SYNTHETIC_MODEL: &str = "<synthetic>";
const ID_NAME_PREFIX: usize = 8;
const SUB_SESSION_NAME: &str = "sub-session";
const TURN_CLOSERS: [&str; 4] = ["end_turn", "stop_sequence", "max_tokens", "refusal"];
const NO_OFFSET: i32 = i32::MIN;
const MIN_ANSWER_MS: i64 = 1_000;
const MIN_ANSWER_TOKENS: u64 = 200;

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
struct StoredMessage {
    at: i64,
    model: u32,
    speed: Speed,
    usage: TokenUsage,
    cost: Cost,
    started_offset_ms: i32,
    ended_offset_ms: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Cost {
    Priced,
    Reported(f32),
}

impl Cost {
    fn from_report(reported_cost: f64) -> Cost {
        if reported_cost.is_finite() && reported_cost > 0.0 {
            Cost::Reported(reported_cost as f32)
        } else {
            Cost::Priced
        }
    }

    fn agent_priced(&self) -> bool {
        match self {
            Cost::Priced => false,
            Cost::Reported(usd) => *usd > 0.0,
        }
    }
}

impl StoredMessage {
    fn new(
        at: DateTime<Utc>,
        model: u32,
        speed: Speed,
        usage: TokenUsage,
        reported_cost: f64,
        opened_at_ms: Option<i64>,
        completed_at_ms: Option<i64>,
    ) -> StoredMessage {
        let base_ms = at.timestamp() * 1_000;
        StoredMessage {
            at: at.timestamp(),
            model,
            speed,
            usage,
            cost: Cost::from_report(reported_cost),
            started_offset_ms: offset_from(base_ms, opened_at_ms),
            ended_offset_ms: offset_from(base_ms, completed_at_ms),
        }
    }

    fn extend_to(&mut self, at: DateTime<Utc>) {
        let candidate = offset_from(self.at * 1_000, Some(at.timestamp_millis()));
        if candidate != NO_OFFSET && candidate > self.ended_offset_ms {
            self.ended_offset_ms = candidate;
        }
    }

    fn started_ms(&self) -> Option<i64> {
        self.moment(self.started_offset_ms)
    }

    fn ended_ms(&self) -> Option<i64> {
        self.moment(self.ended_offset_ms)
    }

    fn moment(&self, offset: i32) -> Option<i64> {
        (offset != NO_OFFSET).then(|| self.at * 1_000 + i64::from(offset))
    }

    fn window_output(&self, from: i64, to: i64) -> f64 {
        match (self.started_ms(), self.ended_ms()) {
            (Some(started), Some(ended)) if ended > started => {
                let share = overlap_ms(started, ended, from, to) as f64 / (ended - started) as f64;
                self.usage.output as f64 * share
            }
            _ => {
                if self
                    .ended_ms()
                    .is_some_and(|ended| ended >= from && ended <= to)
                {
                    self.usage.output as f64
                } else {
                    0.0
                }
            }
        }
    }

    fn reported_cost(&self) -> Option<f64> {
        match self.cost {
            Cost::Reported(usd) => Some(f64::from(usd)),
            Cost::Priced => None,
        }
    }
}

fn offset_from(base_ms: i64, at_ms: Option<i64>) -> i32 {
    let Some(at_ms) = at_ms else {
        return NO_OFFSET;
    };
    (at_ms - base_ms).clamp(i64::from(i32::MIN) + 1, i64::from(i32::MAX)) as i32
}

fn overlap_ms(started: i64, ended: i64, from: i64, to: i64) -> i64 {
    (ended.min(to) - started.max(from)).max(0)
}

fn answer_speed_over<'a>(
    messages: impl Iterator<Item = &'a StoredMessage>,
    from: i64,
    to: i64,
) -> AnswerSpeed {
    let mut speed = AnswerSpeed::default();
    for message in messages {
        if message.usage.output < MIN_ANSWER_TOKENS {
            continue;
        }
        let (Some(started), Some(ended)) = (message.started_ms(), message.ended_ms()) else {
            continue;
        };
        if overlap_ms(started, ended, from, to) == 0 {
            continue;
        }
        let duration = ended - started;
        if duration < MIN_ANSWER_MS {
            continue;
        }
        speed.output_tokens += message.usage.output;
        speed.answer_ms += duration;
    }
    speed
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
    index: usize,
}

impl WindowEntry {
    fn same_key(&self, message_id: &str, request_id: &str) -> bool {
        self.message_id == message_id && self.request_id == request_id
    }
}

#[derive(Debug, Default)]
struct StreamState {
    messages: Vec<StoredMessage>,
    window: VecDeque<WindowEntry>,
    last_record_ms: Option<i64>,
    model: Option<String>,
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
    side_turns: BTreeMap<String, TurnState>,
    streams: BTreeMap<Option<String>, StreamState>,
    subagent_meta: BTreeMap<String, SubagentMeta>,
    opencode: BTreeMap<String, StoredMessage>,
    totals: Option<SessionTotals>,
    children: BTreeMap<String, SessionTotals>,
    child_titles: BTreeMap<String, String>,
    model_ids: Vec<String>,
    model_indexes: BTreeMap<String, u32>,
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
            streams: BTreeMap::new(),
            subagent_meta: BTreeMap::new(),
            opencode: BTreeMap::new(),
            totals: None,
            children: BTreeMap::new(),
            child_titles: BTreeMap::new(),
            model_ids: Vec::new(),
            model_indexes: BTreeMap::new(),
            hidden: false,
        }
    }

    pub fn apply(&mut self, stream: &Stream, line: ClaudeLine) {
        match stream {
            Stream::Main => self.apply_main(line),
            Stream::Subagent(name) => self.apply_subagent(name, line),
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
                .filter(|(name, _)| !self.streams.contains_key(&Some((**name).clone())))
                .filter_map(|(_, turn)| turn.running_since(now))
                .min()
        })
    }

    pub fn running_subagents(&self, now: DateTime<Utc>) -> Vec<SubagentRunning<'_>> {
        self.streams
            .iter()
            .filter_map(|(key, state)| {
                let agent = key.as_deref()?;
                let meta = self.subagent_meta.get(agent);
                if meta.is_some_and(|meta| meta.finished) {
                    return None;
                }
                let turn = self.side_turns.get(agent)?;
                let running_since = turn.running_since(now)?;
                let name = meta
                    .and_then(|meta| meta.description.as_deref())
                    .filter(|description| !description.is_empty())
                    .unwrap_or("subagent")
                    .to_string();
                Some(SubagentRunning {
                    agent,
                    name,
                    model: state
                        .model
                        .as_deref()
                        .or_else(|| meta.and_then(|meta| meta.model.as_deref())),
                    running_since,
                    last_activity: turn.last_activity(),
                })
            })
            .collect()
    }

    pub fn running_sub_sessions(&self, now: DateTime<Utc>) -> Vec<SubagentRunning<'_>> {
        self.side_turns
            .iter()
            .filter(|(id, _)| !self.streams.contains_key(&Some((*id).clone())))
            .filter_map(|(id, turn)| {
                let totals = self.children.get(id);
                Some(SubagentRunning {
                    agent: id,
                    name: self
                        .child_titles
                        .get(id)
                        .cloned()
                        .unwrap_or_else(|| SUB_SESSION_NAME.to_string()),
                    model: totals.and_then(|totals| totals.model.as_deref()),
                    running_since: turn.running_since(now)?,
                    last_activity: turn.last_activity(),
                })
            })
            .collect()
    }

    pub fn sub_session_cost(&self, child: &str) -> f64 {
        self.children
            .get(child)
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
        if self.totals.is_none() && self.children.is_empty() {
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
        let main = self
            .streams
            .get(&None)
            .into_iter()
            .flat_map(|state| &state.messages);
        answer_speed_over(main.chain(self.opencode.values()), from, to)
    }

    pub fn subagent_answer_speed(
        &self,
        agent: &str,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
    ) -> AnswerSpeed {
        let (from, to) = (from.timestamp_millis(), to.timestamp_millis());
        let state = self.streams.get(&Some(agent.to_string()));
        answer_speed_over(
            state.into_iter().flat_map(|state| &state.messages),
            from,
            to,
        )
    }

    pub fn subagent_cost(&self, agent: &str, prices: &PriceTable) -> f64 {
        self.streams
            .get(&Some(agent.to_string()))
            .map_or(0.0, |state| {
                state
                    .messages
                    .iter()
                    .map(|message| self.message_cost(prices, message))
                    .sum()
            })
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
        match stream {
            Stream::Main => {
                self.streams.remove(&None);
                self.title = None;
                self.cwd = None;
                self.model = None;
                self.turn = TurnState::default();
            }
            Stream::Subagent(name) => {
                self.streams.remove(&Some(name.clone()));
                self.side_turns.remove(name);
            }
        }
    }

    fn apply_main(&mut self, line: ClaudeLine) {
        if self.cwd.is_none()
            && let Some(cwd) = line.cwd.filter(|cwd| !cwd.is_empty())
        {
            self.cwd = Some(cwd);
        }
        let touched = record_at(&line.record);
        match line.record {
            ClaudeRecord::Prompt { at } | ClaudeRecord::ToolResult { at } => {
                self.turn.apply(TurnEvent::Open(at));
            }
            ClaudeRecord::Interrupt { at } => {
                self.turn.apply(TurnEvent::Close(at));
            }
            ClaudeRecord::Assistant(message) => {
                let merged = self.count_message(None, &message);
                self.turn.apply(assistant_event(&message, merged));
                if message.model != SYNTHETIC_MODEL {
                    self.model = Some(message.model);
                }
            }
            ClaudeRecord::Title(title) => {
                self.title = Some(title);
            }
            ClaudeRecord::Ignored { at } => {
                if let Some(at) = at {
                    self.turn.apply(TurnEvent::Touch(at));
                }
            }
        }
        self.note_record(None, touched);
    }

    fn apply_subagent(&mut self, name: &str, line: ClaudeLine) {
        let touched = record_at(&line.record);
        if let Some(at) = touched {
            self.turn.apply(TurnEvent::Touch(at));
        }
        match line.record {
            ClaudeRecord::Prompt { at } | ClaudeRecord::ToolResult { at } => {
                self.side_turn(name).apply(TurnEvent::Open(at));
            }
            ClaudeRecord::Interrupt { at } => {
                self.side_turn(name).apply(TurnEvent::Close(at));
            }
            ClaudeRecord::Assistant(message) => {
                let merged = self.count_message(Some(name), &message);
                self.side_turn(name)
                    .apply(assistant_event(&message, merged));
            }
            ClaudeRecord::Title(_) => {}
            ClaudeRecord::Ignored { at } => {
                if let Some(at) = at {
                    self.side_turn(name).apply(TurnEvent::Touch(at));
                }
            }
        }
        self.note_record(Some(name), touched);
    }

    fn note_record(&mut self, key: Option<&str>, at: Option<DateTime<Utc>>) {
        if let Some(at) = at {
            self.streams
                .entry(key.map(str::to_string))
                .or_default()
                .last_record_ms = Some(at.timestamp_millis());
        }
    }

    fn side_turn(&mut self, name: &str) -> &mut TurnState {
        self.side_turns.entry(name.to_string()).or_default()
    }

    fn count_message(&mut self, key: Option<&str>, message: &AssistantMessage) -> bool {
        let model = self.remember_model(&message.model);
        let state = self.streams.entry(key.map(str::to_string)).or_default();
        if message.model != SYNTHETIC_MODEL {
            state.model = Some(message.model.clone());
        }
        let position = state.window.iter().position(|entry| {
            entry.same_key(
                &message.message_id,
                message.request_id.as_deref().unwrap_or_default(),
            )
        });
        if let Some(position) = position {
            let entry = state
                .window
                .remove(position)
                .expect("position comes from the same window");
            let existing = &mut state.messages[entry.index];
            existing.usage = existing.usage.max_each(message.usage);
            existing.extend_to(message.at);
            state.window.push_front(entry);
            return true;
        }
        let stored = StoredMessage::new(
            message.at,
            model,
            message.speed,
            message.usage,
            0.0,
            state.last_record_ms,
            Some(message.at.timestamp_millis()),
        );
        let index = state.messages.len();
        state.messages.push(stored);
        state.window.push_front(WindowEntry {
            message_id: message.message_id.clone(),
            request_id: message.request_id.clone().unwrap_or_default(),
            index,
        });
        if state.window.len() > DEDUP_WINDOW {
            state.window.pop_back();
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

    pub(crate) fn forget_opencode_answers_before(&mut self, before: DateTime<Utc>) {
        let before = before.timestamp();
        self.opencode.retain(|_, stored| stored.at >= before);
    }

    fn all_totals(&self) -> impl Iterator<Item = &SessionTotals> {
        self.totals.iter().chain(self.children.values())
    }

    fn stored_messages(&self) -> impl Iterator<Item = &StoredMessage> {
        self.streams
            .values()
            .flat_map(|state| &state.messages)
            .chain(self.opencode.values())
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

    pub(crate) fn apply_opencode(&mut self, answer: &OpenCodeAnswer) {
        self.store_opencode(answer);
        self.turn.apply(TurnEvent::Touch(answer.at));
    }

    pub(crate) fn apply_opencode_child(&mut self, child: &str, answer: &OpenCodeAnswer) {
        self.store_opencode(answer);
        self.turn.apply(TurnEvent::Touch(answer.at));
        self.side_turn(child).apply(TurnEvent::Touch(answer.at));
    }

    pub(crate) fn set_totals(&mut self, totals: Option<SessionTotals>) {
        self.totals = Some(totals.unwrap_or_else(unpriced_totals));
    }

    pub(crate) fn set_child_totals(&mut self, child: &str, totals: Option<SessionTotals>) {
        self.children
            .insert(child.to_string(), totals.unwrap_or_else(unpriced_totals));
    }

    fn store_opencode(&mut self, answer: &OpenCodeAnswer) {
        let model = self.remember_model(&answer.model);
        self.model = Some(answer.model.clone());
        let stored = StoredMessage::new(
            answer.at,
            model,
            Speed::Standard,
            answer.usage,
            answer.reported_cost,
            Some(answer.at.timestamp_millis()),
            answer.completed.map(|at| at.timestamp_millis()),
        );
        self.opencode.insert(answer.message_id.clone(), stored);
    }

    pub(crate) fn set_title(&mut self, title: &str) {
        self.title = Some(title.to_string());
    }

    pub(crate) fn set_child_title(&mut self, child: &str, title: &str) {
        self.child_titles
            .insert(child.to_string(), title.to_string());
    }

    pub(crate) fn set_cwd(&mut self, cwd: &str) {
        self.cwd = Some(cwd.to_string());
    }

    pub(crate) fn apply_turn(&mut self, event: TurnEvent) {
        self.turn.apply(event);
    }

    pub(crate) fn apply_side_turn(&mut self, child: &str, event: TurnEvent) {
        self.side_turn(child).apply(event);
    }

    pub(crate) fn hold_turn(&mut self, held: bool) {
        self.turn.hold(held);
    }

    pub(crate) fn hold_side_turn(&mut self, child: &str, held: bool) {
        self.side_turn(child).hold(held);
    }

    pub(crate) fn restart_turn(&mut self, at: DateTime<Utc>) {
        self.turn = TurnState::default();
        self.turn.apply(TurnEvent::Open(at));
    }

    pub(crate) fn restart_side_turn(&mut self, child: &str, at: DateTime<Utc>) {
        let mut turn = TurnState::default();
        turn.apply(TurnEvent::Open(at));
        self.side_turns.insert(child.to_string(), turn);
    }

    pub(crate) fn absorb(&mut self, child: &Session) {
        for (message_id, stored) in &child.opencode {
            let name = &child.model_ids[stored.model as usize];
            let model = self.remember_model(name);
            let moved = StoredMessage { model, ..*stored };
            self.opencode.insert(message_id.clone(), moved);
        }
        self.side_turns.insert(child.id.clone(), child.turn);
        if let Some(title) = child.title.as_deref() {
            self.set_child_title(&child.id, title);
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
mod tests {
    use super::*;
    use chrono::TimeDelta;

    const ID: &str = "abcdef0123456789";
    const OPUS: &str = "claude-opus-5-5";

    fn at(hour: u32, minute: u32, second: u32) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(&format!(
            "2026-11-30T{hour:02}:{minute:02}:{second:02}.000Z"
        ))
        .expect("valid timestamp")
        .with_timezone(&Utc)
    }

    fn new_session() -> Session {
        Session::new(Provider::Claude, ID.to_string())
    }

    fn line(record: ClaudeRecord) -> ClaudeLine {
        ClaudeLine { cwd: None, record }
    }

    fn apply_main(session: &mut Session, records: impl IntoIterator<Item = ClaudeRecord>) {
        for record in records {
            session.apply(&Stream::Main, line(record));
        }
    }

    fn apply_subagent(
        session: &mut Session,
        name: &str,
        records: impl IntoIterator<Item = ClaudeRecord>,
    ) {
        let stream = Stream::Subagent(name.to_string());
        for record in records {
            session.apply(&stream, line(record));
        }
    }

    fn usage(input: u64, output: u64) -> TokenUsage {
        TokenUsage {
            input,
            output,
            cache_read: 0,
            cache_write_5m: 0,
            cache_write_1h: 0,
        }
    }

    fn assistant(
        at: DateTime<Utc>,
        message_id: &str,
        request_id: Option<&str>,
        model: &str,
        stop_reason: Option<&str>,
        tokens: TokenUsage,
    ) -> ClaudeRecord {
        ClaudeRecord::Assistant(AssistantMessage {
            at,
            message_id: message_id.to_string(),
            request_id: request_id.map(str::to_string),
            model: model.to_string(),
            stop_reason: stop_reason.map(str::to_string),
            usage: tokens,
            speed: Speed::Standard,
        })
    }

    fn plain(at: DateTime<Utc>, message_id: &str) -> ClaudeRecord {
        assistant(at, message_id, Some("req_1"), OPUS, None, usage(0, 0))
    }

    fn table() -> PriceTable {
        PriceTable::from_json(
            r#"{"models":{"test-model":{"input":1.0,"output":1.0,"cache_read":0.0,"cache_write_5m":0.0,"cache_write_1h":0.0}},"families":{}}"#,
        )
        .expect("valid price table")
    }

    fn within(cost: f64, expected: f64) -> bool {
        (cost - expected).abs() < 1e-9
    }

    #[test]
    fn same_message_id_with_another_request_id_is_a_new_message() {
        let mut session = new_session();
        apply_main(
            &mut session,
            [
                assistant(
                    at(10, 0, 0),
                    "msg_1",
                    Some("req_1"),
                    OPUS,
                    None,
                    usage(1, 0),
                ),
                assistant(
                    at(10, 0, 1),
                    "msg_1",
                    Some("req_2"),
                    OPUS,
                    None,
                    usage(1, 0),
                ),
            ],
        );
        assert_eq!(session.message_count(), 2);
    }

    #[test]
    fn every_final_stop_reason_closes_the_turn() {
        for reason in ["end_turn", "stop_sequence", "max_tokens", "refusal"] {
            let mut session = new_session();
            apply_main(
                &mut session,
                [
                    ClaudeRecord::Prompt { at: at(10, 0, 0) },
                    assistant(at(10, 0, 1), "msg_1", None, OPUS, Some(reason), usage(0, 0)),
                ],
            );
            assert_eq!(session.turn().running_since(at(10, 0, 2)), None, "{reason}");
        }
    }

    #[test]
    fn tool_use_and_tool_result_turn_closes_on_end_turn() {
        let mut session = new_session();
        apply_main(
            &mut session,
            [
                ClaudeRecord::Prompt { at: at(10, 0, 0) },
                assistant(
                    at(10, 0, 5),
                    "msg_1",
                    Some("req_1"),
                    OPUS,
                    Some("tool_use"),
                    usage(0, 0),
                ),
                ClaudeRecord::ToolResult { at: at(10, 0, 6) },
                assistant(
                    at(10, 0, 9),
                    "msg_2",
                    Some("req_1"),
                    OPUS,
                    Some("end_turn"),
                    usage(0, 0),
                ),
            ],
        );
        assert_eq!(session.message_count(), 2);
        assert_eq!(session.turn().running_since(at(10, 0, 10)), None);
    }

    #[test]
    fn turn_stays_open_without_closing_assistant() {
        let mut session = new_session();
        apply_main(
            &mut session,
            [
                ClaudeRecord::Prompt { at: at(10, 0, 0) },
                assistant(
                    at(10, 0, 5),
                    "msg_1",
                    Some("req_1"),
                    OPUS,
                    Some("tool_use"),
                    usage(0, 0),
                ),
                ClaudeRecord::ToolResult { at: at(10, 0, 6) },
            ],
        );
        assert_eq!(
            session.turn().running_since(at(10, 0, 10)),
            Some(at(10, 0, 0))
        );
    }

    #[test]
    fn repeated_streaming_record_merges_usage() {
        let mut session = new_session();
        apply_main(
            &mut session,
            [
                assistant(
                    at(10, 0, 0),
                    "msg_1",
                    Some("req_1"),
                    "test-model",
                    None,
                    usage(0, 5),
                ),
                assistant(
                    at(10, 0, 1),
                    "msg_1",
                    Some("req_1"),
                    "test-model",
                    None,
                    usage(0, 9),
                ),
            ],
        );
        assert_eq!(session.message_count(), 1);
        assert!(
            within(session.cost_total(&table()), 9.0e-6),
            "{:?}",
            session.cost_total(&table())
        );
    }

    #[test]
    fn late_duplicate_of_closed_message_does_not_reopen_turn() {
        let mut session = new_session();
        apply_main(
            &mut session,
            [
                ClaudeRecord::Prompt { at: at(10, 0, 0) },
                assistant(
                    at(10, 0, 5),
                    "msg_1",
                    Some("req_1"),
                    OPUS,
                    Some("end_turn"),
                    usage(0, 0),
                ),
                assistant(
                    at(10, 0, 6),
                    "msg_1",
                    Some("req_1"),
                    OPUS,
                    None,
                    usage(0, 0),
                ),
            ],
        );
        assert_eq!(session.turn().running_since(at(10, 0, 7)), None);
        assert_eq!(session.message_count(), 1);
    }

    #[test]
    fn streaming_duplicates_close_on_the_final_record() {
        let mut session = new_session();
        apply_main(
            &mut session,
            [
                ClaudeRecord::Prompt { at: at(10, 0, 0) },
                assistant(
                    at(10, 0, 1),
                    "msg_1",
                    Some("req_1"),
                    OPUS,
                    None,
                    usage(0, 0),
                ),
                assistant(
                    at(10, 0, 2),
                    "msg_1",
                    Some("req_1"),
                    OPUS,
                    Some("tool_use"),
                    usage(0, 0),
                ),
                assistant(
                    at(10, 0, 3),
                    "msg_1",
                    Some("req_1"),
                    OPUS,
                    Some("end_turn"),
                    usage(0, 0),
                ),
            ],
        );
        assert_eq!(session.turn().running_since(at(10, 0, 4)), None);
        assert_eq!(session.message_count(), 1);
    }

    #[test]
    fn reset_one_subagent_keeps_the_other() {
        let mut session = new_session();
        apply_subagent(&mut session, "a", [plain(at(10, 0, 0), "msg_1")]);
        apply_subagent(&mut session, "b", [plain(at(10, 0, 0), "msg_1")]);
        assert_eq!(session.message_count(), 2);
        session.reset_stream(&Stream::Subagent("a".to_string()));
        assert_eq!(session.message_count(), 1);
    }

    #[test]
    fn merge_keeps_the_maximum_usage() {
        let mut session = new_session();
        apply_main(
            &mut session,
            [
                assistant(
                    at(10, 0, 0),
                    "msg_1",
                    Some("req_1"),
                    "test-model",
                    None,
                    usage(0, 9),
                ),
                assistant(
                    at(10, 0, 1),
                    "msg_1",
                    Some("req_1"),
                    "test-model",
                    None,
                    usage(0, 5),
                ),
            ],
        );
        assert_eq!(session.message_count(), 1);
        assert!(
            within(session.cost_total(&table()), 9.0e-6),
            "{:?}",
            session.cost_total(&table())
        );
    }

    #[test]
    fn window_hit_moves_the_key_to_the_front() {
        let mut session = new_session();
        let mut records: Vec<ClaudeRecord> = vec![plain(at(10, 0, 0), "msg_1")];
        records.extend((2..=16).map(|number| plain(at(10, 0, 0), &format!("msg_{number}"))));
        records.push(plain(at(10, 1, 0), "msg_1"));
        records.push(plain(at(10, 1, 1), "msg_17"));
        records.push(plain(at(10, 1, 2), "msg_1"));
        apply_main(&mut session, records);
        assert_eq!(session.message_count(), 17);
    }

    #[test]
    fn name_keeps_the_first_cwd() {
        let mut session = new_session();
        for cwd in ["J:\\a", "J:\\b"] {
            let mut with_cwd = line(ClaudeRecord::Ignored { at: None });
            with_cwd.cwd = Some(cwd.to_string());
            session.apply(&Stream::Main, with_cwd);
        }
        assert_eq!(session.name(), "a");
    }

    #[test]
    fn key_evicted_from_window_counts_as_new_message() {
        let mut session = new_session();
        let mut records: Vec<ClaudeRecord> = vec![plain(at(10, 0, 0), "msg_1")];
        records.extend((2..=17).map(|number| plain(at(10, 0, 0), &format!("msg_{number}"))));
        records.push(plain(at(10, 1, 0), "msg_1"));
        apply_main(&mut session, records);
        assert_eq!(session.message_count(), 18);
    }

    #[test]
    fn key_still_in_window_merges() {
        let mut session = new_session();
        let mut records: Vec<ClaudeRecord> = vec![plain(at(10, 0, 0), "msg_1")];
        records.extend((2..=16).map(|number| plain(at(10, 0, 0), &format!("msg_{number}"))));
        records.push(plain(at(10, 1, 0), "msg_1"));
        apply_main(&mut session, records);
        assert_eq!(session.message_count(), 16);
    }

    #[test]
    fn same_key_in_two_streams_counts_twice() {
        let mut session = new_session();
        apply_main(&mut session, [plain(at(10, 0, 0), "msg_1")]);
        apply_subagent(&mut session, "a", [plain(at(10, 0, 0), "msg_1")]);
        assert_eq!(session.message_count(), 2);
    }

    #[test]
    fn subagent_closing_message_does_not_close_main_turn() {
        let mut session = new_session();
        apply_main(&mut session, [ClaudeRecord::Prompt { at: at(10, 0, 0) }]);
        apply_subagent(
            &mut session,
            "a",
            [assistant(
                at(10, 0, 30),
                "msg_1",
                Some("req_1"),
                OPUS,
                Some("end_turn"),
                usage(0, 1),
            )],
        );
        assert_eq!(
            session.turn().running_since(at(10, 0, 40)),
            Some(at(10, 0, 0))
        );
        assert_eq!(session.last_activity(), Some(at(10, 0, 30)));
    }

    #[test]
    fn subagent_prompt_does_not_open_main_turn() {
        let mut session = new_session();
        apply_subagent(
            &mut session,
            "a",
            [ClaudeRecord::Prompt { at: at(10, 5, 0) }],
        );
        assert_eq!(session.turn().running_since(at(10, 6, 0)), None);
    }

    #[test]
    fn a_side_turn_of_a_registered_subagent_is_not_the_sessions_own_turn() {
        let mut session = new_session();
        apply_subagent(
            &mut session,
            "agent-1",
            [ClaudeRecord::Prompt { at: at(10, 0, 0) }],
        );
        assert_eq!(
            session.running_since(at(10, 0, 5)),
            Some(at(10, 0, 0)),
            "the session stopped looking running while its subagent's turn was open"
        );
        assert_eq!(
            session.own_running_since(at(10, 0, 5)),
            None,
            "the subagent's own side turn counted as the session's own running turn"
        );
    }

    #[test]
    fn a_side_turn_without_a_stream_counts_as_the_sessions_own_turn() {
        let mut session = new_session();
        session.apply_side_turn("t3-member", TurnEvent::Open(at(10, 0, 0)));
        assert_eq!(
            session.own_running_since(at(10, 0, 5)),
            Some(at(10, 0, 0)),
            "a thread member without its own stream did not keep the session running"
        );
    }

    #[test]
    fn subagent_run_keeps_session_running_after_main_turn_closed() {
        let mut session = new_session();
        apply_main(
            &mut session,
            [
                ClaudeRecord::Prompt { at: at(10, 0, 0) },
                assistant(
                    at(10, 0, 0),
                    "msg_1",
                    Some("req_1"),
                    OPUS,
                    Some("end_turn"),
                    usage(0, 0),
                ),
            ],
        );
        apply_subagent(
            &mut session,
            "a",
            [
                ClaudeRecord::Prompt { at: at(10, 1, 0) },
                plain(at(10, 2, 0), "msg_2"),
            ],
        );
        assert_eq!(session.running_since(at(10, 3, 0)), Some(at(10, 1, 0)));
    }

    #[test]
    fn subagent_closing_message_stops_the_session() {
        let mut session = new_session();
        apply_main(
            &mut session,
            [
                ClaudeRecord::Prompt { at: at(10, 0, 0) },
                assistant(
                    at(10, 0, 0),
                    "msg_1",
                    Some("req_1"),
                    OPUS,
                    Some("end_turn"),
                    usage(0, 0),
                ),
            ],
        );
        apply_subagent(
            &mut session,
            "a",
            [
                ClaudeRecord::Prompt { at: at(10, 1, 0) },
                plain(at(10, 2, 0), "msg_2"),
            ],
        );
        assert_eq!(session.running_since(at(10, 3, 0)), Some(at(10, 1, 0)));
        apply_subagent(
            &mut session,
            "a",
            [assistant(
                at(10, 4, 0),
                "msg_3",
                Some("req_1"),
                OPUS,
                Some("end_turn"),
                usage(0, 0),
            )],
        );
        assert_eq!(session.running_since(at(10, 5, 0)), None);
        assert_eq!(session.last_activity(), Some(at(10, 4, 0)));
    }

    #[test]
    fn main_turn_start_wins_and_the_side_turn_takes_over_after_it() {
        let mut session = new_session();
        apply_main(&mut session, [ClaudeRecord::Prompt { at: at(9, 59, 0) }]);
        apply_subagent(
            &mut session,
            "a",
            [ClaudeRecord::Prompt { at: at(10, 1, 0) }],
        );
        assert_eq!(session.running_since(at(10, 1, 30)), Some(at(9, 59, 0)));
        apply_main(
            &mut session,
            [assistant(
                at(10, 2, 0),
                "msg_1",
                Some("req_1"),
                OPUS,
                Some("end_turn"),
                usage(0, 0),
            )],
        );
        assert_eq!(session.running_since(at(10, 3, 0)), Some(at(10, 1, 0)));
    }

    #[test]
    fn subagent_silent_for_ten_minutes_is_not_running() {
        let mut session = new_session();
        apply_subagent(
            &mut session,
            "a",
            [ClaudeRecord::Prompt { at: at(10, 1, 0) }],
        );
        assert_eq!(session.running_since(at(10, 5, 0)), Some(at(10, 1, 0)));
        assert_eq!(session.running_since(at(10, 11, 0)), None);
    }

    #[test]
    fn subagent_records_keep_an_open_main_turn_alive_but_never_reopen_a_closed_one() {
        let mut session = new_session();
        apply_main(
            &mut session,
            [
                ClaudeRecord::Prompt { at: at(10, 0, 0) },
                assistant(
                    at(10, 0, 1),
                    "msg_1",
                    Some("req_1"),
                    OPUS,
                    Some("end_turn"),
                    usage(0, 0),
                ),
            ],
        );
        apply_subagent(
            &mut session,
            "a",
            [
                ClaudeRecord::Prompt { at: at(10, 1, 0) },
                ClaudeRecord::ToolResult { at: at(10, 1, 30) },
                ClaudeRecord::Ignored {
                    at: Some(at(10, 2, 0)),
                },
                plain(at(10, 2, 30), "msg_2"),
            ],
        );
        assert_eq!(session.turn().last_activity(), Some(at(10, 2, 30)));
        assert_eq!(session.turn().running_since(at(10, 3, 0)), None);
        assert_eq!(session.last_activity(), Some(at(10, 2, 30)));
    }

    #[test]
    fn a_foreground_subagent_keeps_the_waiting_main_turn_running_past_ten_minutes() {
        let mut session = new_session();
        apply_main(&mut session, [ClaudeRecord::Prompt { at: at(10, 0, 0) }]);
        apply_subagent(
            &mut session,
            "a",
            [
                ClaudeRecord::Prompt { at: at(10, 1, 0) },
                plain(at(10, 8, 0), "msg_2"),
                plain(at(10, 16, 0), "msg_3"),
            ],
        );
        assert_eq!(
            session.turn().running_since(at(10, 20, 0)),
            Some(at(10, 0, 0))
        );
        assert_eq!(session.running_since(at(10, 20, 0)), Some(at(10, 0, 0)));
    }

    #[test]
    fn claude_main_turn_still_idles_out_after_ten_minutes() {
        let mut session = new_session();
        apply_main(&mut session, [ClaudeRecord::Prompt { at: at(10, 0, 0) }]);
        assert_eq!(session.running_since(at(10, 9, 59)), Some(at(10, 0, 0)));
        assert_eq!(session.running_since(at(10, 10, 0)), None);
    }

    #[test]
    fn last_title_wins() {
        let mut session = new_session();
        apply_main(
            &mut session,
            [
                ClaudeRecord::Title("A".to_string()),
                ClaudeRecord::Title("B".to_string()),
            ],
        );
        assert_eq!(session.name(), "B");
    }

    #[test]
    fn name_comes_from_last_cwd_component() {
        let mut session = new_session();
        let mut with_cwd = line(ClaudeRecord::Ignored { at: None });
        with_cwd.cwd = Some("J:\\proj\\demo\\".to_string());
        session.apply(&Stream::Main, with_cwd);
        assert_eq!(session.name(), "demo");
    }

    #[test]
    fn name_falls_back_to_id_prefix() {
        assert_eq!(new_session().name(), "abcdef01");
    }

    #[test]
    fn synthetic_message_keeps_model_but_shows_in_models_seen() {
        let mut session = new_session();
        apply_main(
            &mut session,
            [
                assistant(
                    at(10, 0, 0),
                    "msg_1",
                    Some("req_1"),
                    OPUS,
                    None,
                    usage(0, 0),
                ),
                assistant(
                    at(10, 0, 1),
                    "msg_2",
                    Some("req_1"),
                    "<synthetic>",
                    None,
                    usage(0, 0),
                ),
            ],
        );
        assert_eq!(session.model(), Some(OPUS));
        assert_eq!(
            session.models_seen(),
            BTreeSet::from([OPUS.to_string(), "<synthetic>".to_string()])
        );
    }

    #[test]
    fn unpriced_model_is_listed_and_costs_nothing() {
        let prices = PriceTable::embedded();
        let mut session = new_session();
        apply_main(
            &mut session,
            [
                assistant(
                    at(10, 0, 0),
                    "msg_1",
                    Some("req_1"),
                    "qwen3.8-flash-next",
                    None,
                    usage(0, 100),
                ),
                assistant(
                    at(10, 0, 1),
                    "msg_2",
                    Some("req_1"),
                    OPUS,
                    None,
                    usage(1_000, 0),
                ),
            ],
        );
        assert_eq!(
            session.unpriced_models(&prices, at(0, 0, 0)),
            BTreeSet::from(["qwen3.8-flash-next".to_string()])
        );
        assert!(
            within(session.cost_total(&prices), 1_000.0 * 4.0 / 1e6),
            "{:?}",
            session.cost_total(&prices)
        );
    }

    #[test]
    fn cost_between_selects_by_second() {
        let prices = PriceTable::embedded();
        let mut session = new_session();
        apply_main(
            &mut session,
            [
                assistant(
                    at(9, 0, 0),
                    "msg_1",
                    Some("req_1"),
                    OPUS,
                    None,
                    usage(1_000_000, 0),
                ),
                assistant(
                    at(11, 0, 0),
                    "msg_2",
                    Some("req_1"),
                    OPUS,
                    None,
                    usage(1_000_000, 0),
                ),
            ],
        );
        assert!(
            within(session.cost_total(&prices), 8.0),
            "{:?}",
            session.cost_total(&prices)
        );
        let cost = session.cost_between(&prices, at(10, 0, 0), at(12, 0, 0));
        assert!(within(cost, 4.0), "{cost:?}");
    }

    #[test]
    fn cost_between_includes_from_and_excludes_to() {
        let prices = PriceTable::embedded();
        let mut session = new_session();
        apply_main(
            &mut session,
            [
                assistant(
                    at(10, 0, 0),
                    "msg_1",
                    Some("req_1"),
                    OPUS,
                    None,
                    usage(1_000_000, 0),
                ),
                assistant(
                    at(11, 0, 0),
                    "msg_2",
                    Some("req_1"),
                    OPUS,
                    None,
                    usage(1_000_000, 0),
                ),
            ],
        );
        let cost = session.cost_between(&prices, at(10, 0, 0), at(11, 0, 0));
        assert!(within(cost, 4.0), "{cost:?}");
    }

    #[test]
    fn cost_by_model_between_groups_the_window_money_by_model() {
        let prices = PriceTable::embedded();
        let mut session = new_session();
        apply_main(
            &mut session,
            [
                assistant(
                    at(9, 0, 0),
                    "msg_1",
                    Some("req_1"),
                    OPUS,
                    None,
                    usage(1_000_000, 0),
                ),
                assistant(
                    at(10, 30, 0),
                    "msg_2",
                    Some("req_1"),
                    "claude-sonnet-5-5",
                    None,
                    usage(1_000_000, 0),
                ),
                assistant(
                    at(11, 0, 0),
                    "msg_3",
                    Some("req_1"),
                    OPUS,
                    None,
                    usage(1_000_000, 0),
                ),
            ],
        );
        let by_model = session.cost_by_model_between(&prices, at(10, 0, 0), at(12, 0, 0));
        assert_eq!(by_model.len(), 2, "{by_model:?}");
        assert_eq!(by_model[0].0, OPUS);
        assert!(within(by_model[0].1, 4.0), "{:?}", by_model[0]);
        assert_eq!(by_model[1].0, "claude-sonnet-5-5");
        assert!(within(by_model[1].1, 2.0), "{:?}", by_model[1]);
    }

    #[test]
    fn reset_main_keeps_subagent_messages() {
        let mut session = new_session();
        apply_main(
            &mut session,
            [
                ClaudeRecord::Title("A".to_string()),
                plain(at(10, 0, 0), "msg_1"),
            ],
        );
        apply_subagent(&mut session, "a", [plain(at(10, 0, 0), "msg_2")]);
        session.reset_stream(&Stream::Main);
        assert_eq!(session.message_count(), 1);
        assert_eq!(session.name(), "abcdef01");
        assert_eq!(session.model(), None);
        assert_eq!(session.turn().last_activity(), None);
    }

    #[test]
    fn reset_subagent_keeps_main_messages() {
        let mut session = new_session();
        apply_main(&mut session, [plain(at(10, 0, 0), "msg_1")]);
        apply_subagent(
            &mut session,
            "a",
            [plain(at(10, 0, 0), "msg_2"), plain(at(10, 0, 1), "msg_3")],
        );
        session.reset_stream(&Stream::Subagent("a".to_string()));
        assert_eq!(session.message_count(), 1);
    }

    #[test]
    fn ignored_without_time_never_touches_turn() {
        let mut session = new_session();
        apply_main(&mut session, [ClaudeRecord::Ignored { at: None }]);
        assert_eq!(session.turn().last_activity(), None);
    }

    fn stamp(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text)
            .expect("valid timestamp")
            .with_timezone(&Utc)
    }

    fn opencode_answer(
        message_id: &str,
        at: DateTime<Utc>,
        completed: Option<DateTime<Utc>>,
        output: u64,
    ) -> OpenCodeAnswer {
        OpenCodeAnswer {
            session_id: ID.to_string(),
            message_id: message_id.to_string(),
            at,
            completed,
            model: OPUS.to_string(),
            usage: usage(0, output),
            reported_cost: 0.0,
        }
    }

    #[test]
    fn answer_speed_runs_from_the_record_before_it_to_the_last_merged_line() {
        let mut session = new_session();
        apply_main(
            &mut session,
            [
                ClaudeRecord::Prompt { at: at(10, 0, 0) },
                assistant(
                    at(10, 0, 5),
                    "msg_1",
                    Some("req_1"),
                    OPUS,
                    None,
                    usage(0, 300),
                ),
                assistant(
                    at(10, 0, 15),
                    "msg_1",
                    Some("req_1"),
                    OPUS,
                    None,
                    usage(0, 450),
                ),
                ClaudeRecord::ToolResult { at: at(10, 0, 16) },
                assistant(
                    at(10, 0, 20),
                    "msg_2",
                    Some("req_1"),
                    OPUS,
                    None,
                    usage(0, 250),
                ),
            ],
        );
        let first = session.answer_speed_between(at(9, 55, 16), at(10, 0, 16));
        assert_eq!(
            first.output_tokens, 450,
            "the merged line's usage is the answer's"
        );
        assert_eq!(
            first.answer_ms, 15_000,
            "from the prompt to the last merged line"
        );
        assert_eq!(first.tokens_per_second(), Some(30.0));
        let both = session.answer_speed_between(at(9, 55, 20), at(10, 0, 20));
        assert_eq!(both.output_tokens, 700);
        assert_eq!(
            both.answer_ms, 19_000,
            "the second answer starts at the tool result"
        );
        assert!(within(
            both.tokens_per_second().unwrap_or_default(),
            700_000.0 / 19_000.0
        ));
        assert_eq!(
            session.overlap_weighted_output_tokens_between(at(9, 59, 16), at(10, 0, 16)),
            450.0
        );
    }

    #[test]
    fn an_answer_without_a_preceding_record_has_no_duration_yet_feeds_the_island() {
        let mut session = new_session();
        apply_main(
            &mut session,
            [assistant(
                at(10, 0, 0),
                "msg_1",
                Some("req_1"),
                OPUS,
                None,
                usage(0, 250),
            )],
        );
        assert_eq!(
            session
                .answer_speed_between(at(9, 55, 0), at(10, 0, 10))
                .tokens_per_second(),
            None
        );
        assert_eq!(
            session.overlap_weighted_output_tokens_between(at(9, 59, 10), at(10, 0, 10)),
            250.0
        );
    }

    #[test]
    fn an_opencode_answer_starts_at_created_and_counts_only_once_completed() {
        let mut session = Session::new(Provider::OpenCode, ID.to_string());
        session.apply_opencode(&opencode_answer("m1", at(10, 0, 0), None, 1_000));
        assert_eq!(
            session
                .answer_speed_between(at(9, 55, 0), at(10, 0, 10))
                .tokens_per_second(),
            None
        );
        assert_eq!(
            session.overlap_weighted_output_tokens_between(at(9, 59, 0), at(10, 0, 10)),
            0.0,
            "an answer without completed is not an ended one"
        );
        session.apply_opencode(&opencode_answer(
            "m1",
            at(10, 0, 0),
            Some(at(10, 0, 10)),
            1_000,
        ));
        assert!(within(
            session
                .answer_speed_between(at(9, 55, 10), at(10, 0, 10))
                .tokens_per_second()
                .unwrap_or_default(),
            100.0
        ));
        assert_eq!(
            session.overlap_weighted_output_tokens_between(at(9, 59, 10), at(10, 0, 10)),
            1_000.0
        );
    }

    #[test]
    fn the_island_window_counts_an_answer_ending_exactly_sixty_seconds_back() {
        let mut session = Session::new(Provider::OpenCode, ID.to_string());
        let now = at(10, 1, 0);
        session.apply_opencode(&opencode_answer(
            "edge",
            at(10, 0, 0),
            Some(at(10, 0, 0)),
            60,
        ));
        session.apply_opencode(&opencode_answer(
            "gone",
            at(10, 0, 0),
            Some(stamp("2026-11-30T10:00:00.000Z") - chrono::TimeDelta::milliseconds(1)),
            600,
        ));
        assert_eq!(
            session
                .overlap_weighted_output_tokens_between(now - chrono::TimeDelta::seconds(60), now),
            60.0
        );
    }

    #[test]
    fn the_row_window_closes_at_five_minutes_and_skips_answers_without_a_usable_duration() {
        let mut session = new_session();
        apply_main(
            &mut session,
            [
                assistant(
                    at(9, 58, 0),
                    "msg_0",
                    Some("req_0"),
                    OPUS,
                    None,
                    usage(0, 700),
                ),
                ClaudeRecord::Prompt { at: at(9, 54, 50) },
                assistant(
                    at(9, 54, 55),
                    "msg_1",
                    Some("req_1"),
                    OPUS,
                    None,
                    usage(0, 500),
                ),
                assistant(
                    at(9, 55, 0),
                    "msg_1",
                    Some("req_1"),
                    OPUS,
                    None,
                    usage(0, 1_000),
                ),
                ClaudeRecord::Prompt {
                    at: stamp("2026-11-30T09:59:59.001Z"),
                },
                assistant(
                    stamp("2026-11-30T09:59:59.002Z"),
                    "msg_2",
                    Some("req_2"),
                    OPUS,
                    None,
                    usage(0, 500),
                ),
                assistant(
                    stamp("2026-11-30T09:59:59.999Z"),
                    "msg_2",
                    Some("req_2"),
                    OPUS,
                    None,
                    usage(0, 500),
                ),
            ],
        );
        let speed = session.answer_speed_between(at(9, 54, 59), at(10, 0, 0));
        assert_eq!(
            speed.output_tokens, 1_000,
            "only the ten-second answer counts"
        );
        assert_eq!(speed.answer_ms, 10_000);
        assert!(within(speed.tokens_per_second().unwrap_or_default(), 100.0));
        assert_eq!(
            session.overlap_weighted_output_tokens_between(at(9, 59, 0), at(10, 0, 0)),
            500.0,
            "the sub-second answer has no row speed but feeds the island"
        );
    }

    #[test]
    fn an_error_answer_without_output_tokens_is_neither_row_speed_nor_island_output() {
        let mut session = new_session();
        apply_main(
            &mut session,
            [
                ClaudeRecord::Prompt { at: at(10, 0, 0) },
                assistant(
                    at(10, 2, 0),
                    "err",
                    None,
                    SYNTHETIC_MODEL,
                    Some("stop_sequence"),
                    usage(0, 0),
                ),
                ClaudeRecord::Prompt { at: at(10, 2, 5) },
                assistant(
                    at(10, 2, 15),
                    "ok",
                    Some("req_ok"),
                    OPUS,
                    Some("end_turn"),
                    usage(0, 1_000),
                ),
            ],
        );
        let speed = session.answer_speed_between(at(9, 57, 20), at(10, 2, 20));
        assert_eq!(speed.output_tokens, 1_000);
        assert_eq!(
            speed.answer_ms, 10_000,
            "a two-minute zero-token error answer is not generation time"
        );
        assert!(within(speed.tokens_per_second().unwrap_or_default(), 100.0));
        assert_eq!(
            session.overlap_weighted_output_tokens_between(at(10, 1, 20), at(10, 2, 20)),
            1_000.0
        );
    }

    #[test]
    fn short_answers_feed_the_island_but_only_long_answers_move_the_row_speed() {
        let mut lines: Vec<ClaudeRecord> = vec![ClaudeRecord::Prompt { at: at(10, 0, 0) }];
        let mut clock = at(10, 0, 0);
        for step in 0..10u32 {
            let long = step == 4 || step == 9;
            let (output, millis) = if long { (1_200, 15_000) } else { (40, 3_400) };
            clock += TimeDelta::milliseconds(millis);
            lines.push(assistant(
                clock,
                &format!("msg_{step}"),
                Some("req_1"),
                OPUS,
                Some("tool_use"),
                usage(0, output),
            ));
            clock += TimeDelta::seconds(2);
            lines.push(ClaudeRecord::ToolResult { at: clock });
        }
        let mut session = new_session();
        apply_main(&mut session, lines);
        let speed = session.answer_speed_between(clock - TimeDelta::minutes(5), clock);
        assert_eq!(speed.output_tokens, 2_400);
        assert_eq!(speed.answer_ms, 30_000, "only the two long answers count");
        assert!(within(speed.tokens_per_second().unwrap_or_default(), 80.0));
        assert!(
            within(
                session
                    .overlap_weighted_output_tokens_between(clock - TimeDelta::minutes(1), clock),
                2_560.0 + 40.0 * 2_400.0 / 3_400.0
            ),
            "the island counts the full answers that ended inside its minute and the 2.4 s of \
             the earlier answer that ran into it"
        );
    }

    #[test]
    fn subagent_records_never_move_the_start_of_a_main_stream_answer() {
        let mut session = new_session();
        apply_main(
            &mut session,
            [
                ClaudeRecord::Prompt { at: at(10, 0, 0) },
                assistant(
                    at(10, 0, 5),
                    "main1",
                    Some("req_1"),
                    OPUS,
                    Some("tool_use"),
                    usage(0, 250),
                ),
            ],
        );
        apply_subagent(
            &mut session,
            "agent-1",
            [ClaudeRecord::Prompt { at: at(10, 0, 6) }],
        );
        apply_main(&mut session, [ClaudeRecord::Prompt { at: at(10, 0, 7) }]);
        apply_subagent(
            &mut session,
            "agent-1",
            [assistant(
                at(10, 0, 26),
                "sub1",
                Some("req_2"),
                OPUS,
                Some("end_turn"),
                usage(0, 2_000),
            )],
        );
        apply_main(
            &mut session,
            [
                ClaudeRecord::ToolResult { at: at(10, 1, 0) },
                assistant(
                    at(10, 1, 10),
                    "main2",
                    Some("req_3"),
                    OPUS,
                    Some("end_turn"),
                    usage(0, 300),
                ),
            ],
        );
        let speed = session.answer_speed_between(at(9, 56, 20), at(10, 1, 20));
        assert_eq!(speed.output_tokens, 2_550);
        assert_eq!(
            speed.answer_ms, 35_000,
            "5 s + 20 s + 10 s: the subagent records never shift a main answer's start"
        );
    }

    #[test]
    fn the_row_window_counts_answers_overlapping_it_not_only_those_ending_in_it() {
        let started_before_window = {
            let mut session = new_session();
            apply_main(
                &mut session,
                [
                    ClaudeRecord::Prompt { at: at(9, 59, 40) },
                    assistant(
                        at(10, 0, 2),
                        "overlap",
                        Some("req_1"),
                        OPUS,
                        Some("end_turn"),
                        usage(0, 500),
                    ),
                ],
            );
            session
        };
        let ended_after_window = {
            let mut session = new_session();
            apply_main(
                &mut session,
                [
                    ClaudeRecord::Prompt { at: at(9, 59, 40) },
                    assistant(
                        at(10, 0, 10),
                        "late",
                        Some("req_1"),
                        OPUS,
                        Some("end_turn"),
                        usage(0, 500),
                    ),
                ],
            );
            session
        };
        let touched_the_start_edge = {
            let mut session = new_session();
            apply_main(
                &mut session,
                [
                    ClaudeRecord::Prompt { at: at(9, 59, 35) },
                    assistant(
                        at(10, 0, 0),
                        "edge",
                        Some("req_1"),
                        OPUS,
                        Some("end_turn"),
                        usage(0, 500),
                    ),
                ],
            );
            session
        };
        assert!(
            within(
                started_before_window
                    .answer_speed_between(at(10, 0, 0), at(10, 0, 5))
                    .tokens_per_second()
                    .unwrap_or_default(),
                500_000.0 / 22_000.0
            ),
            "an answer started 20 s ago and ended 3 s ago still gives a session speed"
        );
        assert!(
            within(
                ended_after_window
                    .answer_speed_between(at(10, 0, 0), at(10, 0, 5))
                    .tokens_per_second()
                    .unwrap_or_default(),
                500_000.0 / 30_000.0
            ),
            "an answer whose span reaches into the window counts even if it ended after it"
        );
        assert_eq!(
            touched_the_start_edge
                .answer_speed_between(at(10, 0, 0), at(10, 0, 5))
                .tokens_per_second(),
            None,
            "an answer ending exactly at the window start has no share inside it"
        );
    }

    #[test]
    fn stored_message_stays_small() {
        assert!(
            std::mem::size_of::<StoredMessage>() <= 72,
            "{}",
            std::mem::size_of::<StoredMessage>()
        );
    }

    #[test]
    fn provider_and_id_are_reported() {
        let session = new_session();
        assert_eq!(session.provider(), Provider::Claude);
        assert_eq!(session.id(), ID);
    }

    #[test]
    fn claude_stored_messages_have_no_reported_cost() {
        let mut session = new_session();
        apply_main(&mut session, [plain(at(10, 0, 0), "msg_1")]);
        assert!(
            session
                .stored_messages()
                .all(|message| message.reported_cost().is_none())
        );
    }
}
