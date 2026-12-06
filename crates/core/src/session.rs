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
mod tests;
