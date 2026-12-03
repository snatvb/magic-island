use std::collections::{BTreeMap, BTreeSet, VecDeque};

use chrono::{DateTime, Utc};

use crate::claude::record::{AssistantMessage, ClaudeLine, ClaudeRecord};
use crate::opencode::{OpenCodeAnswer, SessionTotals};
use crate::pricing::{PriceLookup, PriceTable, Speed, TokenUsage};
use crate::turn::{TurnEvent, TurnState};

const DEDUP_WINDOW: usize = 16;
const SYNTHETIC_MODEL: &str = "<synthetic>";
const ID_NAME_PREFIX: usize = 8;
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

#[derive(Clone, Copy, Debug, PartialEq)]
struct StoredMessage {
    at: i64,
    model: u32,
    speed: Speed,
    usage: TokenUsage,
    cost: Cost,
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
    ) -> StoredMessage {
        StoredMessage {
            at: at.timestamp(),
            model,
            speed,
            usage,
            cost: Cost::from_report(reported_cost),
        }
    }

    fn reported_cost(&self) -> Option<f64> {
        match self.cost {
            Cost::Reported(usd) => Some(f64::from(usd)),
            Cost::Priced => None,
        }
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
    opencode: BTreeMap<String, StoredMessage>,
    totals: Option<SessionTotals>,
    children: BTreeMap<String, SessionTotals>,
    model_ids: Vec<String>,
    model_indexes: BTreeMap<String, u32>,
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
            opencode: BTreeMap::new(),
            totals: None,
            children: BTreeMap::new(),
            model_ids: Vec::new(),
            model_indexes: BTreeMap::new(),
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

    pub fn reported_models(&self, week_start: DateTime<Utc>) -> BTreeSet<String> {
        self.stored_messages()
            .filter(|message| message.at >= week_start.timestamp())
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
        week_start: DateTime<Utc>,
    ) -> BTreeSet<String> {
        self.stored_messages()
            .filter(|message| message.at >= week_start.timestamp())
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
    }

    fn apply_subagent(&mut self, name: &str, line: ClaudeLine) {
        if let Some(at) = record_at(&line.record) {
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
    }

    fn side_turn(&mut self, name: &str) -> &mut TurnState {
        self.side_turns.entry(name.to_string()).or_default()
    }

    fn count_message(&mut self, key: Option<&str>, message: &AssistantMessage) -> bool {
        let model = self.remember_model(&message.model);
        let stored = StoredMessage::new(message.at, model, message.speed, message.usage, 0.0);
        let state = self.streams.entry(key.map(str::to_string)).or_default();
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
            state.window.push_front(entry);
            return true;
        }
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

    fn costs_by_model(
        &self,
        prices: &PriceTable,
        within: impl Fn(i64) -> bool,
    ) -> Vec<(&str, f64)> {
        let mut totals: BTreeMap<&str, f64> = BTreeMap::new();
        for message in self.stored_messages().filter(|message| within(message.at)) {
            let model = self.model_ids[message.model as usize].as_str();
            let cost = prices
                .cost_with_report(
                    model,
                    &message.usage,
                    message.speed,
                    message.reported_cost(),
                )
                .unwrap_or_default();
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
        );
        self.opencode.insert(answer.message_id.clone(), stored);
    }

    pub(crate) fn set_title(&mut self, title: &str) {
        self.title = Some(title.to_string());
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

    #[test]
    fn stored_message_stays_small() {
        assert!(
            std::mem::size_of::<StoredMessage>() <= 64,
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
