use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, Utc};
use serde_json::Value;

use crate::pricing::TokenUsage;
use crate::session::{Provider, Session};
use crate::turn::TurnEvent;

#[derive(Clone, Debug, PartialEq)]
pub struct OpenCodeAnswer {
    pub session_id: String,
    pub message_id: String,
    pub at: DateTime<Utc>,
    pub completed: Option<DateTime<Utc>>,
    pub model: String,
    pub usage: TokenUsage,
    pub reported_cost: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SessionTotals {
    pub model: Option<String>,
    pub reported_cost: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OpenCodeSessionRow {
    pub id: String,
    pub parent_id: Option<String>,
    pub directory: Option<String>,
    pub title: Option<String>,
    pub busy: Option<DateTime<Utc>>,
    pub idle: Option<DateTime<Utc>>,
    pub totals: Option<SessionTotals>,
}

fn timestamp(value: Option<&Value>) -> Option<DateTime<Utc>> {
    value
        .and_then(Value::as_i64)
        .and_then(DateTime::from_timestamp_millis)
}

fn token_count(tokens: Option<&Value>, keys: &[&str]) -> u64 {
    let Some(mut node) = tokens else {
        return 0;
    };
    for key in keys {
        let Some(next) = node.get(*key) else {
            return 0;
        };
        node = next;
    }
    node.as_u64().unwrap_or_default()
}

fn model_name(model: &Value) -> Option<String> {
    if !model.is_object() {
        return None;
    }
    let model_id = model
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())?;
    match model.get("providerID").and_then(Value::as_str) {
        Some(provider) if !provider.is_empty() => Some(format!("{provider}/{model_id}")),
        _ => Some(model_id.to_string()),
    }
}

pub fn parse_session_model(data: &str) -> Option<String> {
    serde_json::from_str::<Value>(data)
        .ok()
        .and_then(|model| model_name(&model))
}

pub fn parse_answer(session_id: &str, message_id: &str, data: &str) -> Option<OpenCodeAnswer> {
    let parsed: Value = serde_json::from_str(data).ok()?;
    let time = parsed.get("time").filter(|time| time.is_object())?;
    let at = timestamp(time.get("created"))?;
    let name = model_name(parsed.get("model")?)?;
    let tokens = parsed.get("tokens").filter(|tokens| tokens.is_object());
    let usage = TokenUsage {
        input: token_count(tokens, &["input"]),
        output: token_count(tokens, &["output"]) + token_count(tokens, &["reasoning"]),
        cache_read: token_count(tokens, &["cache", "read"]),
        cache_write_5m: token_count(tokens, &["cache", "write"]),
        cache_write_1h: 0,
    };
    let reported_cost = parsed
        .get("cost")
        .and_then(Value::as_f64)
        .filter(|cost| cost.is_finite() && *cost > 0.0)
        .unwrap_or_default();
    Some(OpenCodeAnswer {
        session_id: session_id.to_string(),
        message_id: message_id.to_string(),
        at,
        completed: timestamp(time.get("completed")),
        model: name,
        usage,
        reported_cost,
    })
}

type LastRun = (Option<DateTime<Utc>>, Option<DateTime<Utc>>);

fn restarts_after(previous: Option<LastRun>, busy: Option<DateTime<Utc>>) -> bool {
    busy.is_some_and(|busy| {
        previous
            .as_ref()
            .is_none_or(|(last, _)| *last != Some(busy))
    })
}

fn row_is_busy(busy: Option<DateTime<Utc>>, idle: Option<DateTime<Utc>>) -> bool {
    busy.is_some_and(|busy| idle.is_none_or(|idle| idle < busy))
}

#[derive(Debug, Default)]
pub struct OpenCodeStore {
    sessions: BTreeMap<String, Session>,
    parents: HashMap<String, String>,
    known: HashMap<String, LastRun>,
}

impl OpenCodeStore {
    pub fn clear(&mut self) {
        self.sessions.clear();
        self.parents.clear();
        self.known.clear();
    }

    pub fn apply_session(&mut self, row: OpenCodeSessionRow) {
        let totals = row.totals;
        let parent = row
            .parent_id
            .as_deref()
            .filter(|parent| *parent != row.id)
            .map(|parent| self.resolve_parent(parent));
        let previous = self.known.insert(row.id.clone(), (row.busy, row.idle));
        let restarts = restarts_after(previous, row.busy);
        if let Some(parent) = parent {
            self.parents.insert(row.id.clone(), parent.clone());
            if let Some(child) = self.sessions.remove(&row.id) {
                self.entry(&parent).absorb(&child);
            }
            let session = self.entry(&parent);
            session.set_child_totals(&row.id, totals);
            if let Some(title) = row.title.as_deref().filter(|title| !title.is_empty()) {
                session.set_child_title(&row.id, title);
            }
            if let Some(busy) = row.busy {
                if restarts {
                    session.restart_side_turn(&row.id, busy);
                } else {
                    session.apply_side_turn(&row.id, TurnEvent::Open(busy));
                }
                if let Some(idle) = row.idle.filter(|idle| *idle >= busy) {
                    session.apply_side_turn(&row.id, TurnEvent::Close(idle));
                }
            }
            session.hold_side_turn(&row.id, row_is_busy(row.busy, row.idle));
            return;
        }
        let session = self.entry(&row.id);
        session.set_totals(totals);
        if let Some(title) = row.title.as_deref().filter(|title| !title.is_empty()) {
            session.set_title(title);
        }
        if let Some(directory) = row
            .directory
            .as_deref()
            .filter(|directory| !directory.is_empty())
        {
            session.set_cwd(directory);
        }
        if let Some(busy) = row.busy {
            if restarts {
                session.restart_turn(busy);
            } else {
                session.apply_turn(TurnEvent::Open(busy));
            }
            if let Some(idle) = row.idle.filter(|idle| *idle >= busy) {
                session.apply_turn(TurnEvent::Close(idle));
            }
        }
        session.hold_turn(row_is_busy(row.busy, row.idle));
    }

    pub fn apply_answer(&mut self, answer: OpenCodeAnswer) {
        let id = answer.session_id.clone();
        let parent = self.resolve_parent(&id);
        if parent == id {
            self.entry(&id).apply_opencode(&answer);
        } else {
            self.entry(&parent).apply_opencode_child(&id, &answer);
        }
    }

    pub fn sessions(&self) -> impl Iterator<Item = &Session> {
        self.sessions.values()
    }

    pub fn forget_inactive(&mut self, before: DateTime<Utc>, now: DateTime<Utc>) -> usize {
        let stale: Vec<String> = self
            .sessions
            .values()
            .filter(|session| {
                session.running_since(now).is_none()
                    && session.last_activity().is_none_or(|last| last < before)
            })
            .map(|session| session.id().to_string())
            .collect();
        for id in &stale {
            self.sessions.remove(id);
            self.known.remove(id);
            self.parents.remove(id);
        }
        for session in self.sessions.values_mut() {
            session.forget_opencode_answers_before(before);
        }
        self.parents
            .retain(|_, parent| self.sessions.contains_key(parent));
        self.known
            .retain(|id, _| self.sessions.contains_key(id) || self.parents.contains_key(id));
        self.parents.shrink_to_fit();
        self.known.shrink_to_fit();
        stale.len()
    }

    fn entry(&mut self, id: &str) -> &mut Session {
        self.sessions
            .entry(id.to_string())
            .or_insert_with(|| Session::new(Provider::OpenCode, id.to_string()))
    }

    fn resolve_parent(&self, id: &str) -> String {
        let mut current = id.to_string();
        let mut hops = 0;
        while let Some(parent) = self.parents.get(&current) {
            if parent == &current || hops >= 8 {
                break;
            }
            current = parent.clone();
            hops += 1;
        }
        current
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::island::{Memory, SnapshotInput, build_snapshot};
    use crate::period::Period;
    use crate::pricing::PriceTable;
    use crate::settings::SpeedWindows;
    use chrono::Utc;

    fn stamp(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text)
            .expect("valid timestamp")
            .with_timezone(&Utc)
    }

    fn at(hour: u32, minute: u32) -> DateTime<Utc> {
        stamp(&format!("2026-11-30T{hour:02}:{minute:02}:00.000Z"))
    }

    const FULL: &str = r#"{"time":{"created":1764670000000,"firstToken":1764670001000,"streamed":1764670002000,"completed":1764670003000},
     "agent":"build","model":{"id":"qwen3.8-flash-next","providerID":"gateway","variant":"max"},
     "finish":"stop","rawFinish":"stop","cost":0.0123,
     "tokens":{"input":1200,"output":300,"reasoning":50,"cache":{"read":9000,"write":400}},
     "content":[],"snapshot":{"start":"x","end":"y","files":[]}}"#;

    fn row(
        id: &str,
        parent_id: Option<&str>,
        directory: Option<&str>,
        title: Option<&str>,
        busy: Option<DateTime<Utc>>,
        idle: Option<DateTime<Utc>>,
    ) -> OpenCodeSessionRow {
        row_with_totals(id, parent_id, directory, title, busy, idle, None)
    }

    fn row_with_totals(
        id: &str,
        parent_id: Option<&str>,
        directory: Option<&str>,
        title: Option<&str>,
        busy: Option<DateTime<Utc>>,
        idle: Option<DateTime<Utc>>,
        totals: Option<SessionTotals>,
    ) -> OpenCodeSessionRow {
        OpenCodeSessionRow {
            id: id.to_string(),
            parent_id: parent_id.map(str::to_string),
            directory: directory.map(str::to_string),
            title: title.map(str::to_string),
            busy,
            idle,
            totals,
        }
    }

    fn totals(model: Option<&str>, reported_cost: f64) -> SessionTotals {
        SessionTotals {
            model: model.map(str::to_string),
            reported_cost,
        }
    }

    fn answer(
        session_id: &str,
        message_id: &str,
        model: &str,
        usage: TokenUsage,
        reported: f64,
    ) -> OpenCodeAnswer {
        OpenCodeAnswer {
            session_id: session_id.to_string(),
            message_id: message_id.to_string(),
            at: at(10, 0),
            completed: Some(at(10, 1)),
            model: model.to_string(),
            usage,
            reported_cost: reported,
        }
    }

    fn usage(input: u64, output: u64) -> TokenUsage {
        TokenUsage {
            input,
            output,
            ..TokenUsage::default()
        }
    }

    fn priced_table() -> PriceTable {
        PriceTable::from_json(
            r#"{"models":{"test-model":{"input":1.0,"output":1.0,"cache_read":0.0,"cache_write_5m":0.0,"cache_write_1h":0.0}},"families":{}}"#,
        )
        .expect("valid price table")
    }

    fn within(cost: f64, expected: f64) -> bool {
        (cost - expected).abs() < 1e-9
    }

    fn store_with_answers(answers: impl IntoIterator<Item = OpenCodeAnswer>) -> OpenCodeStore {
        let mut store = OpenCodeStore::default();
        for answer in answers {
            store.apply_answer(answer);
        }
        store
    }

    fn session<'a>(store: &'a OpenCodeStore, id: &str) -> &'a Session {
        store
            .sessions()
            .find(|session| session.id() == id)
            .expect("session present")
    }

    #[test]
    fn a_busy_child_keeps_its_title_whether_it_arrives_before_or_after_its_parent() {
        let now = stamp("2025-12-02T10:06:40.000Z");
        let busy = Some(now - chrono::TimeDelta::seconds(5));
        let parent = row("ses_p", None, None, Some("main"), busy, None);
        let early = row("ses_a", None, None, Some("early child"), busy, None);
        let early_linked = row(
            "ses_a",
            Some("ses_p"),
            None,
            Some("early child"),
            busy,
            None,
        );
        let late = row("ses_b", Some("ses_p"), None, Some("late child"), busy, None);
        let mut store = OpenCodeStore::default();
        store.apply_session(early);
        store.apply_session(parent);
        store.apply_session(early_linked);
        store.apply_session(late);
        let names: Vec<String> = session(&store, "ses_p")
            .running_sub_sessions(now)
            .into_iter()
            .map(|sub_session| sub_session.name)
            .collect();
        assert_eq!(names, ["early child", "late child"]);
    }

    #[test]
    fn parse_full_answer() {
        let parsed = parse_answer("s1", "m1", FULL).expect("valid answer");
        assert_eq!(parsed.session_id, "s1");
        assert_eq!(parsed.message_id, "m1");
        assert_eq!(parsed.model, "gateway/qwen3.8-flash-next");
        assert_eq!(
            parsed.usage,
            TokenUsage {
                input: 1200,
                output: 350,
                cache_read: 9000,
                cache_write_5m: 400,
                cache_write_1h: 0,
            }
        );
        assert!(
            within(parsed.reported_cost, 0.0123),
            "{:?}",
            parsed.reported_cost
        );
        assert_eq!(parsed.at, stamp("2025-12-02T10:06:40.000Z"));
        assert_eq!(parsed.completed, Some(stamp("2025-12-02T10:06:43.000Z")));
    }

    #[test]
    fn parse_answer_without_completion() {
        let json = r#"{"time":{"created":1764670000000},"model":{"id":"m","providerID":"p"},"tokens":{"output":5}}"#;
        let parsed = parse_answer("s1", "m1", json).expect("valid answer");
        assert_eq!(parsed.completed, None);
        assert_eq!(parsed.usage.output, 5);
        assert!(
            within(parsed.reported_cost, 0.0),
            "{:?}",
            parsed.reported_cost
        );
    }

    #[test]
    fn parse_answer_without_provider_id() {
        let json = r#"{"time":{"created":1764670000000},"model":{"id":"qwen3.8-flash-next"}}"#;
        let parsed = parse_answer("s1", "m1", json).expect("valid answer");
        assert_eq!(parsed.model, "qwen3.8-flash-next");
    }

    #[test]
    fn parse_answer_cost_missing_negative_or_text_is_zero() {
        for json in [
            r#"{"time":{"created":1764670000000},"model":{"id":"m"}}"#,
            r#"{"time":{"created":1764670000000},"model":{"id":"m"},"cost":-1}"#,
            r#"{"time":{"created":1764670000000},"model":{"id":"m"},"cost":"x"}"#,
        ] {
            let parsed = parse_answer("s1", "m1", json).expect("valid answer");
            assert!(
                within(parsed.reported_cost, 0.0),
                "{json} -> {:?}",
                parsed.reported_cost
            );
        }
    }

    #[test]
    fn parse_answer_rejects_invalid_json() {
        assert!(parse_answer("s1", "m1", "{").is_none());
    }

    #[test]
    fn parse_answer_rejects_missing_created() {
        let json = r#"{"time":{"completed":1764670003000},"model":{"id":"m"}}"#;
        assert!(parse_answer("s1", "m1", json).is_none());
    }

    #[test]
    fn parse_answer_rejects_missing_or_empty_model_id() {
        for json in [
            r#"{"time":{"created":1764670000000}}"#,
            r#"{"time":{"created":1764670000000},"model":{}}"#,
            r#"{"time":{"created":1764670000000},"model":{"id":""}}"#,
        ] {
            assert!(parse_answer("s1", "m1", json).is_none(), "{json}");
        }
    }

    #[test]
    fn parse_answer_ignores_unknown_fields_everywhere() {
        let json = r#"{"alien":1,"time":{"created":1764670000000,"alien":"x"},"model":{"id":"m","providerID":"p","alien":true},"tokens":{"input":7,"alien":[1,2],"cache":{"read":3,"alien":null}},"weird":{"a":{"b":2}}}"#;
        let parsed = parse_answer("s1", "m1", json).expect("valid answer");
        assert_eq!(parsed.model, "p/m");
        assert_eq!(parsed.usage.input, 7);
        assert_eq!(parsed.usage.cache_read, 3);
    }

    #[test]
    fn streaming_answer_with_same_id_counts_once_and_costs_the_last() {
        let first = r#"{"time":{"created":1764670000000},"model":{"id":"test-model"},"tokens":{"output":100}}"#;
        let second = r#"{"time":{"created":1764670000000},"model":{"id":"test-model"},"tokens":{"output":300}}"#;
        let mut store = OpenCodeStore::default();
        for json in [first, second] {
            let parsed = parse_answer("s1", "m1", json).expect("valid answer");
            store.apply_answer(parsed);
        }
        let session = session(&store, "s1");
        assert_eq!(session.message_count(), 1);
        let cost = session.cost_total(&priced_table());
        assert!(within(cost, 300.0e-6), "{cost:?}");
    }

    #[test]
    fn reported_price_is_used_when_the_model_is_unpriced() {
        let store = store_with_answers([answer(
            "s1",
            "m1",
            "gateway/qwen3.8-flash-next",
            usage(100, 20),
            0.5,
        )]);
        let session = session(&store, "s1");
        let prices = PriceTable::embedded();
        let cost = session.cost_total(&prices);
        assert!(within(cost, 0.5), "{cost:?}");
        assert!(session.unpriced_models(&prices, at(0, 0)).is_empty());
    }

    #[test]
    fn override_beats_the_reported_price() {
        let store = store_with_answers([answer(
            "s1",
            "m1",
            "gateway/qwen3.8-flash-next",
            usage(1_000_000, 0),
            0.5,
        )]);
        let mut prices = PriceTable::embedded();
        prices.set_overrides(std::collections::BTreeMap::from([(
            "gateway/qwen3.8-flash-next".to_string(),
            crate::pricing::ModelPrice {
                input: 2.0,
                ..crate::pricing::ModelPrice::default()
            },
        )]));
        let cost = session(&store, "s1").cost_total(&prices);
        assert!(within(cost, 2.0), "{cost:?}");
    }

    #[test]
    fn zero_reported_price_falls_back_to_the_builtin_table() {
        let store = store_with_answers([answer(
            "s1",
            "m1",
            "claude-opus-5-5",
            usage(1_000_000, 0),
            0.0,
        )]);
        let cost = session(&store, "s1").cost_total(&PriceTable::embedded());
        assert!(within(cost, 4.0), "{cost:?}");
    }

    #[test]
    fn zero_reported_price_on_an_unknown_model_costs_nothing_and_is_unpriced() {
        let store =
            store_with_answers([answer("s1", "m1", "gateway/unknown-x", usage(0, 500), 0.0)]);
        let session = session(&store, "s1");
        let prices = PriceTable::embedded();
        let cost = session.cost_total(&prices);
        assert!(within(cost, 0.0), "{cost:?}");
        assert_eq!(
            session.unpriced_models(&prices, at(0, 0)),
            std::collections::BTreeSet::from(["gateway/unknown-x".to_string()])
        );
    }

    #[test]
    fn session_busy_without_idle_is_running() {
        let mut store = OpenCodeStore::default();
        store.apply_session(row("s1", None, None, None, Some(at(10, 0)), None));
        let session = session(&store, "s1");
        assert_eq!(session.provider(), Provider::OpenCode);
        assert_eq!(session.turn().running_since(at(10, 5)), Some(at(10, 0)));
    }

    #[test]
    fn session_busy_and_idle_is_not_running() {
        let mut store = OpenCodeStore::default();
        store.apply_session(row(
            "s1",
            None,
            None,
            None,
            Some(at(10, 0)),
            Some(at(10, 5)),
        ));
        let session = session(&store, "s1");
        assert_eq!(session.turn().running_since(at(10, 8)), None);
        assert_eq!(session.turn().last_activity(), Some(at(10, 5)));
    }

    #[test]
    fn a_run_that_ends_in_the_same_millisecond_it_started_is_not_running() {
        let mut store = OpenCodeStore::default();
        store.apply_session(row(
            "s1",
            None,
            None,
            None,
            Some(at(10, 0)),
            Some(at(10, 0)),
        ));
        let session = session(&store, "s1");
        assert_eq!(session.turn().running_since(at(10, 1)), None);
    }

    #[test]
    fn newer_busy_reopens_the_turn_at_its_own_time() {
        let mut store = OpenCodeStore::default();
        store.apply_session(row(
            "s1",
            None,
            None,
            None,
            Some(at(10, 0)),
            Some(at(10, 5)),
        ));
        store.apply_session(row("s1", None, None, None, Some(at(10, 10)), None));
        let session = session(&store, "s1");
        assert_eq!(session.turn().running_since(at(10, 15)), Some(at(10, 10)));
    }

    #[test]
    fn subagent_row_routes_answers_to_the_parent_and_yields_only_the_parent() {
        let mut store = OpenCodeStore::default();
        store.apply_session(row("c1", Some("p1"), None, None, None, None));
        store.apply_answer(answer(
            "c1",
            "m1",
            "gateway/qwen3.8-flash-next",
            usage(100, 20),
            0.5,
        ));
        assert_eq!(store.sessions().count(), 1);
        let parent = session(&store, "p1");
        assert_eq!(parent.message_count(), 1);
        let cost = parent.cost_total(&PriceTable::embedded());
        assert!(within(cost, 0.5), "{cost:?}");
    }

    #[test]
    fn answer_before_its_session_row_is_kept_and_the_row_fills_the_rest() {
        let mut store = store_with_answers([answer(
            "s1",
            "m1",
            "gateway/qwen3.8-flash-next",
            usage(100, 20),
            0.5,
        )]);
        store.apply_session(row(
            "s1",
            None,
            Some("J:\\proj\\demo"),
            Some("Fix the build"),
            Some(at(10, 0)),
            None,
        ));
        let session = session(&store, "s1");
        assert_eq!(session.name(), "Fix the build");
        assert_eq!(session.message_count(), 1);
        assert_eq!(session.turn().running_since(at(10, 5)), Some(at(10, 0)));
    }

    #[test]
    fn subagent_answer_before_its_row_moves_into_the_parent() {
        let mut store = store_with_answers([answer(
            "c1",
            "m1",
            "gateway/qwen3.8-flash-next",
            usage(100, 20),
            0.5,
        )]);
        store.apply_session(row(
            "p1",
            None,
            None,
            None,
            Some(at(10, 0)),
            Some(at(10, 5)),
        ));
        store.apply_session(row("c1", Some("p1"), None, None, Some(at(10, 0)), None));
        assert_eq!(store.sessions().count(), 1);
        let parent = session(&store, "p1");
        assert_eq!(parent.message_count(), 1);
        let cost = parent.cost_total(&PriceTable::embedded());
        assert!(within(cost, 0.5), "{cost:?}");
        assert_eq!(parent.turn().running_since(at(10, 8)), None);
    }

    #[test]
    fn child_busy_row_keeps_the_parent_running() {
        let mut store = OpenCodeStore::default();
        store.apply_session(row(
            "p1",
            None,
            None,
            None,
            Some(at(9, 50)),
            Some(at(9, 55)),
        ));
        store.apply_session(row("c1", Some("p1"), None, None, Some(at(10, 0)), None));
        let parent = session(&store, "p1");
        assert_eq!(parent.running_since(at(10, 5)), Some(at(10, 0)));
    }

    #[test]
    fn child_idle_row_stops_the_parent() {
        let mut store = OpenCodeStore::default();
        store.apply_session(row("c1", Some("p1"), None, None, Some(at(10, 0)), None));
        assert_eq!(
            session(&store, "p1").running_since(at(10, 3)),
            Some(at(10, 0))
        );
        store.apply_session(row(
            "c1",
            Some("p1"),
            None,
            None,
            Some(at(10, 0)),
            Some(at(10, 5)),
        ));
        let parent = session(&store, "p1");
        assert_eq!(parent.running_since(at(10, 8)), None);
        assert_eq!(parent.last_activity(), Some(at(10, 5)));
    }

    #[test]
    fn newer_child_busy_restarts_its_run() {
        let mut store = OpenCodeStore::default();
        store.apply_session(row(
            "c1",
            Some("p1"),
            None,
            None,
            Some(at(10, 0)),
            Some(at(10, 5)),
        ));
        store.apply_session(row("c1", Some("p1"), None, None, Some(at(10, 10)), None));
        let parent = session(&store, "p1");
        assert_eq!(parent.running_since(at(10, 15)), Some(at(10, 10)));
    }

    #[test]
    fn child_answers_keep_a_waiting_parent_turn_running_past_ten_minutes() {
        let mut store = OpenCodeStore::default();
        store.apply_session(row("p1", None, None, None, Some(at(10, 0)), None));
        store.apply_session(row("c1", Some("p1"), None, None, Some(at(10, 1)), None));
        for (minute, id) in [(8, "m1"), (16, "m2")] {
            store.apply_answer(OpenCodeAnswer {
                at: at(10, minute),
                ..answer("c1", id, "gateway/qwen3.8-flash-next", usage(1, 1), 0.0)
            });
        }
        let parent = session(&store, "p1");
        assert_eq!(parent.turn().running_since(at(10, 20)), Some(at(10, 0)));
    }

    #[test]
    fn child_answers_never_open_the_parents_main_turn() {
        let mut store = OpenCodeStore::default();
        store.apply_session(row("c1", Some("p1"), None, None, None, None));
        store.apply_answer(answer(
            "c1",
            "m1",
            "gateway/qwen3.8-flash-next",
            usage(100, 20),
            0.5,
        ));
        let parent = session(&store, "p1");
        assert_eq!(parent.message_count(), 1);
        assert_eq!(parent.turn().running_since(at(10, 1)), None);
        assert_eq!(parent.last_activity(), Some(at(10, 0)));
    }

    #[test]
    fn child_first_seen_top_level_keeps_its_run_when_moved_into_parent() {
        let mut store = OpenCodeStore::default();
        store.apply_session(row("c1", None, None, None, Some(at(10, 0)), None));
        store.apply_session(row("c1", Some("p1"), None, None, Some(at(10, 0)), None));
        assert_eq!(store.sessions().count(), 1);
        let parent = session(&store, "p1");
        assert_eq!(parent.running_since(at(10, 5)), Some(at(10, 0)));
    }

    #[test]
    fn forget_inactive_drops_only_the_stale_idle_session() {
        let mut store = OpenCodeStore::default();
        store.apply_session(row(
            "old",
            None,
            None,
            None,
            Some(stamp("2026-11-20T10:00:00.000Z")),
            Some(stamp("2026-11-20T10:00:05.000Z")),
        ));
        store.apply_session(row(
            "running",
            None,
            None,
            None,
            Some(stamp("2026-11-25T06:19:00.000Z")),
            None,
        ));
        store.apply_answer(answer(
            "recent",
            "m1",
            "gateway/qwen3.8-flash-next",
            usage(100, 20),
            0.5,
        ));
        let before = stamp("2026-11-23T00:00:00.000Z");
        let now = stamp("2026-11-25T06:20:00.000Z");
        assert_eq!(store.forget_inactive(before, now), 1);
        let ids: Vec<&str> = store.sessions().map(|session| session.id()).collect();
        assert!(ids.contains(&"running"), "{ids:?}");
        assert!(ids.contains(&"recent"), "{ids:?}");
        assert!(!ids.contains(&"old"), "{ids:?}");
    }

    #[test]
    fn a_session_running_over_monday_without_an_opencode_price_counts_only_this_weeks_answers() {
        let mut store = OpenCodeStore::default();
        store.apply_session(row("s1", None, None, None, Some(at(9, 0)), None));
        store.apply_answer(OpenCodeAnswer {
            at: at(9, 0) - chrono::TimeDelta::days(1),
            ..answer("s1", "sunday", "claude-opus-5-5", usage(1_000_000, 0), 0.0)
        });
        store.apply_answer(OpenCodeAnswer {
            at: at(9, 30),
            ..answer("s1", "monday", "claude-opus-5-5", usage(1_000_000, 0), 0.0)
        });
        store.forget_inactive(at(0, 0), at(9, 31));
        let cost = session(&store, "s1").cost_total(&PriceTable::embedded());
        assert!(
            within(cost, 4.0),
            "an island running over Monday must show what a restart shows, this week's answers: {cost:?}"
        );
    }

    #[test]
    fn forget_inactive_keeps_a_parent_with_a_running_child() {
        let mut store = OpenCodeStore::default();
        store.apply_session(row(
            "p1",
            None,
            None,
            None,
            Some(stamp("2026-11-20T10:00:00.000Z")),
            Some(stamp("2026-11-20T10:00:05.000Z")),
        ));
        store.apply_session(row(
            "c1",
            Some("p1"),
            None,
            None,
            Some(stamp("2026-11-22T23:55:00.000Z")),
            None,
        ));
        assert_eq!(
            store.forget_inactive(
                stamp("2026-11-23T00:00:00.000Z"),
                stamp("2026-11-23T00:01:00.000Z")
            ),
            0
        );
        assert!(store.sessions().any(|session| session.id() == "p1"));
    }

    #[test]
    fn a_busy_opencode_session_stays_running_through_a_quiet_gap_of_more_than_ten_minutes() {
        let mut store = OpenCodeStore::default();
        store.apply_session(row("s1", None, None, None, Some(at(10, 0)), None));
        store.apply_answer(answer("s1", "a1", "gateway/m", usage(0, 10), 0.1));
        let session = session(&store, "s1");
        assert_eq!(
            session.running_since(at(10, 11)),
            Some(at(10, 0)),
            "the row says busy with no idle, yet after 10 quiet minutes the island shows it idle"
        );
    }

    #[test]
    fn a_row_and_a_late_answer_in_one_read_leave_the_busy_session_running() {
        let mut store = OpenCodeStore::default();
        store.apply_session(row("s1", None, None, None, Some(at(10, 0)), None));
        store.apply_answer(answer("s1", "a1", "gateway/m", usage(0, 10), 0.1));
        store.apply_session(row("s1", None, None, None, Some(at(10, 0)), None));
        store.apply_answer(answer("s1", "a2", "gateway/m", usage(0, 10), 0.1));
        let after_first_read = session(&store, "s1").running_since(at(10, 12));
        store.apply_session(row("s1", None, None, None, Some(at(10, 0)), None));
        store.apply_answer(OpenCodeAnswer {
            at: at(10, 12),
            ..answer("s1", "a2", "gateway/m", usage(0, 20), 0.1)
        });
        let after_second_read = session(&store, "s1").running_since(at(10, 12));
        assert_eq!(
            (after_first_read, after_second_read),
            (Some(at(10, 0)), Some(at(10, 0))),
            "the read order (rows, then answers) closes the busy turn for one read cycle"
        );
    }

    #[test]
    fn a_busy_child_row_keeps_the_parent_running_through_a_twenty_minute_quiet_gap() {
        let mut store = OpenCodeStore::default();
        store.apply_session(row(
            "p1",
            None,
            None,
            None,
            Some(at(10, 0)),
            Some(at(10, 0)),
        ));
        store.apply_session(row("c1", Some("p1"), None, None, Some(at(10, 1)), None));
        store.apply_session(row("c1", Some("p1"), None, None, Some(at(10, 1)), None));
        let parent = session(&store, "p1");
        assert_eq!(
            parent.running_since(at(10, 21)),
            Some(at(10, 1)),
            "the child row is busy with no idle, yet a quiet gap stops the parent"
        );
    }

    #[test]
    fn a_model_reported_in_one_answer_and_not_in_another_still_flags_the_zero_answer() {
        let store = store_with_answers([
            answer("s1", "priced", "gateway/mixed", usage(0, 1_000), 0.5),
            answer("s1", "free", "gateway/mixed", usage(0, 5_000_000), 0.0),
        ]);
        let prices = PriceTable::embedded();
        let snapshot = build_snapshot(
            store.sessions(),
            SnapshotInput {
                links: &[],
                prices: &prices,
                limits: &[],
                now: at(10, 5),
                tz: &Utc,
                windows: SpeedWindows::default(),
                period: Period::default(),
                ledger: None,
                memory: Memory::empty(),
            },
        );
        assert!(within(snapshot.today_usd, 0.5), "{:?}", snapshot.today_usd);
        assert!(
            snapshot.unpriced_models.contains("gateway/mixed"),
            "an answer of 5M tokens is counted as $0 and the model is not flagged: unpriced = {:?}",
            snapshot.unpriced_models
        );
    }

    fn week_of_subagents(
        store: &mut OpenCodeStore,
        monday: DateTime<Utc>,
        week: i64,
        per_week: i64,
    ) {
        for s in 0..per_week {
            let id = format!("ses_w{week:03}_parent_{s:05}_0123456789");
            let busy = monday + chrono::TimeDelta::minutes(s);
            store.apply_session(row(
                &id,
                None,
                None,
                None,
                Some(busy),
                Some(busy + chrono::TimeDelta::seconds(30)),
            ));
            let child = format!("ses_w{week:03}_child__{s:05}_0123456789");
            store.apply_session(row(
                &child,
                Some(&id),
                None,
                None,
                Some(busy),
                Some(busy + chrono::TimeDelta::seconds(20)),
            ));
            store.apply_answer(answer(
                &child,
                &format!("{child}-a"),
                "gateway/m",
                usage(1, 1),
                0.01,
            ));
        }
    }

    #[test]
    fn the_known_map_is_empty_after_fifty_two_weeks_of_forgotten_subagents() {
        let mut store = OpenCodeStore::default();
        let start = stamp("2026-01-05T00:00:00.000Z");
        let mut after_forget = Vec::new();
        for week in 0..52_i64 {
            let monday = start + chrono::TimeDelta::weeks(week);
            week_of_subagents(&mut store, monday, week, 40);
            let next_monday = monday + chrono::TimeDelta::days(7);
            store.forget_inactive(next_monday, next_monday);
            after_forget.push((store.sessions().count(), store.known.len()));
        }
        eprintln!(
            "k5c: after forget, (sessions, known) at weeks 1, 26, 52: {:?} {:?} {:?}",
            after_forget[0], after_forget[25], after_forget[51]
        );
        assert_eq!(
            after_forget[51],
            (0, 0),
            "every session is forgotten, yet the known map keeps one entry per subagent ever seen"
        );
    }

    #[test]
    fn an_old_answer_without_a_price_does_not_flag_a_model_priced_this_week() {
        let mut store = OpenCodeStore::default();
        store.apply_session(row("s", None, None, None, Some(at(10, 0)), Some(at(10, 1))));
        store.apply_answer(OpenCodeAnswer {
            at: stamp("2026-09-30T10:00:00.000Z"),
            ..answer("s", "old", "gateway/mixed", usage(0, 5_000_000), 0.0)
        });
        store.apply_answer(answer("s", "new", "gateway/mixed", usage(0, 10), 0.1));
        let snapshot = build_snapshot(
            store.sessions(),
            SnapshotInput {
                links: &[],
                prices: &PriceTable::embedded(),
                limits: &[],
                now: at(10, 2),
                tz: &Utc,
                windows: SpeedWindows::default(),
                period: Period::default(),
                ledger: None,
                memory: Memory::empty(),
            },
        );
        eprintln!(
            "k5c: unpriced {:?}, week ${:.2}",
            snapshot.unpriced_models, snapshot.week_usd
        );
        assert!(
            snapshot.unpriced_models.is_empty(),
            "every answer this week is priced by OpenCode, yet the model is flagged by an answer from two months ago"
        );
    }

    #[test]
    fn parse_session_model_reads_the_opencode_model_json() {
        assert_eq!(
            parse_session_model(
                r#"{"id":"qwen3.8-flash-next","providerID":"gateway","variant":"max"}"#
            ),
            Some("gateway/qwen3.8-flash-next".to_string())
        );
        assert_eq!(
            parse_session_model(r#"{"id":"qwen3.8-flash-next"}"#),
            Some("qwen3.8-flash-next".to_string())
        );
        for broken in [
            "{",
            "null",
            "[1]",
            r#"{"id":""}"#,
            r#"{"providerID":"gateway"}"#,
        ] {
            assert_eq!(parse_session_model(broken), None, "{broken}");
        }
    }

    #[test]
    fn the_session_row_totals_cost_the_session_whole_and_not_the_stored_answers() {
        let mut store = OpenCodeStore::default();
        store.apply_answer(answer(
            "s1",
            "m1",
            "gateway/unknown-x",
            usage(0, 5_000_000),
            0.0,
        ));
        store.apply_session(row_with_totals(
            "s1",
            None,
            None,
            None,
            Some(at(10, 0)),
            Some(at(10, 5)),
            Some(totals(Some("gateway/unknown-x"), 8.0)),
        ));
        let cost = session(&store, "s1").cost_total(&PriceTable::embedded());
        assert!(
            within(cost, 8.0),
            "the row must cost OpenCode's own whole-session total: {cost:?}"
        );
    }

    #[test]
    fn an_own_price_never_re_prices_the_session_cost_opencode_reported() {
        let mut store = OpenCodeStore::default();
        store.apply_session(row_with_totals(
            "s1",
            None,
            None,
            None,
            Some(at(10, 0)),
            Some(at(10, 5)),
            Some(totals(Some("gateway/qwen3.8-flash-next"), 5.0)),
        ));
        let mut prices = PriceTable::embedded();
        prices.set_overrides(std::collections::BTreeMap::from([(
            "gateway/qwen3.8-flash-next".to_string(),
            crate::pricing::ModelPrice {
                input: 1.0,
                ..crate::pricing::ModelPrice::default()
            },
        )]));
        let cost = session(&store, "s1").cost_total(&prices);
        assert!(
            within(cost, 5.0),
            "the row is OpenCode's own session cost; an own price never re-prices it: {cost:?}"
        );
    }

    #[test]
    fn session_totals_without_a_reported_cost_fall_back_to_the_stored_answers() {
        let mut store = OpenCodeStore::default();
        store.apply_session(row_with_totals(
            "s1",
            None,
            None,
            None,
            Some(at(10, 0)),
            Some(at(10, 5)),
            Some(totals(Some("claude-opus-5-5"), 0.0)),
        ));
        store.apply_answer(answer(
            "s1",
            "m1",
            "claude-opus-5-5",
            usage(1_000_000, 0),
            0.0,
        ));
        let cost = session(&store, "s1").cost_total(&PriceTable::embedded());
        assert!(
            within(cost, 4.0),
            "OpenCode did not price the session: the row is the stored answers priced one by one: {cost:?}"
        );
    }

    #[test]
    fn session_totals_without_a_model_use_the_reported_cost_and_never_a_price() {
        let mut store = OpenCodeStore::default();
        store.apply_session(row_with_totals(
            "s1",
            None,
            None,
            None,
            Some(at(10, 0)),
            Some(at(10, 5)),
            Some(totals(None, 3.0)),
        ));
        let mut prices = PriceTable::embedded();
        prices.set_overrides(std::collections::BTreeMap::from([(
            "claude-opus-5-5".to_string(),
            crate::pricing::ModelPrice {
                input: 9.0,
                ..crate::pricing::ModelPrice::default()
            },
        )]));
        let session = session(&store, "s1");
        let cost = session.cost_total(&prices);
        assert!(within(cost, 3.0), "{cost:?}");
        assert!(
            session.models_seen().is_empty(),
            "{:?}",
            session.models_seen()
        );
        assert!(session.reported_models(at(0, 0)).is_empty());
    }

    #[test]
    fn a_model_priced_only_in_the_session_totals_is_seen_and_reported() {
        let mut store = OpenCodeStore::default();
        store.apply_session(row_with_totals(
            "s1",
            None,
            None,
            None,
            Some(at(10, 0)),
            Some(at(10, 1)),
            Some(totals(Some("mystery-1"), 6.5)),
        ));
        let session = session(&store, "s1");
        let prices = PriceTable::embedded();
        assert!(within(session.cost_total(&prices), 6.5));
        assert_eq!(
            session.models_seen(),
            std::collections::BTreeSet::from(["mystery-1".to_string()])
        );
        assert_eq!(
            session.reported_models(at(0, 0)),
            std::collections::BTreeSet::from(["mystery-1".to_string()])
        );
        assert!(
            session.unpriced_models(&prices, at(0, 0)).is_empty(),
            "the model has no answer this week, so it must not be flagged unpriced"
        );
    }

    #[test]
    fn an_unreported_totals_model_is_seen_but_not_reported() {
        let mut store = OpenCodeStore::default();
        store.apply_session(row_with_totals(
            "s1",
            None,
            None,
            None,
            Some(at(10, 0)),
            Some(at(10, 1)),
            Some(totals(Some("mystery-1"), 0.0)),
        ));
        let session = session(&store, "s1");
        let prices = PriceTable::embedded();
        assert!(within(session.cost_total(&prices), 0.0));
        assert!(session.models_seen().contains("mystery-1"));
        assert!(session.reported_models(at(0, 0)).is_empty());
    }

    #[test]
    fn the_parent_row_adds_the_opencode_prices_of_its_children() {
        let mut store = OpenCodeStore::default();
        store.apply_session(row_with_totals(
            "p1",
            None,
            None,
            None,
            Some(at(10, 0)),
            Some(at(10, 5)),
            Some(totals(Some("claude-opus-5-5"), 3.0)),
        ));
        store.apply_session(row_with_totals(
            "c1",
            Some("p1"),
            None,
            None,
            Some(at(10, 1)),
            Some(at(10, 4)),
            Some(totals(Some("claude-sonnet-5-5"), 2.0)),
        ));
        let cost = session(&store, "p1").cost_total(&PriceTable::embedded());
        assert!(within(cost, 5.0), "{cost:?}");
    }

    #[test]
    fn a_parent_without_an_opencode_price_keeps_its_answers_next_to_a_priced_child() {
        let mut store = OpenCodeStore::default();
        store.apply_session(row(
            "p1",
            None,
            None,
            None,
            Some(at(10, 0)),
            Some(at(10, 5)),
        ));
        store.apply_answer(answer(
            "p1",
            "m1",
            "claude-opus-5-5",
            usage(1_000_000, 0),
            0.0,
        ));
        store.apply_session(row_with_totals(
            "c1",
            Some("p1"),
            None,
            None,
            Some(at(10, 1)),
            Some(at(10, 4)),
            Some(totals(Some("claude-sonnet-5-5"), 2.0)),
        ));
        let cost = session(&store, "p1").cost_total(&PriceTable::embedded());
        assert!(
            within(cost, 4.0),
            "the parent has no OpenCode price, so the row is the stored answers priced one by one: {cost:?}"
        );
    }

    #[test]
    fn day_and_week_sums_stay_the_stored_answers_when_the_row_has_totals() {
        let mut store = OpenCodeStore::default();
        store.apply_answer(answer(
            "s1",
            "m1",
            "claude-opus-5-5",
            usage(1_000_000, 0),
            0.0,
        ));
        store.apply_session(row_with_totals(
            "s1",
            None,
            None,
            None,
            Some(at(10, 0)),
            Some(at(10, 5)),
            Some(totals(Some("claude-opus-5-5"), 80.0)),
        ));
        let session = session(&store, "s1");
        let prices = PriceTable::embedded();
        assert!(within(session.cost_total(&prices), 80.0));
        let day = session.cost_between(&prices, at(0, 0), at(23, 59));
        assert!(
            within(day, 4.0),
            "day and week sums must stay the per-answer rule of the stored week answers: {day:?}"
        );
    }

    #[test]
    fn a_child_opencode_did_not_price_sends_the_whole_row_to_the_stored_answers() {
        let mut store = OpenCodeStore::default();
        store.apply_session(row_with_totals(
            "p1",
            None,
            None,
            None,
            Some(at(10, 0)),
            Some(at(10, 5)),
            Some(totals(Some("claude-opus-5-5"), 9.0)),
        ));
        store.apply_session(row_with_totals(
            "c1",
            Some("p1"),
            None,
            None,
            Some(at(10, 1)),
            Some(at(10, 4)),
            Some(totals(Some("claude-opus-5-5"), 0.0)),
        ));
        store.apply_answer(answer(
            "c1",
            "m1",
            "claude-opus-5-5",
            usage(1_000_000, 0),
            0.0,
        ));
        let cost = session(&store, "p1").cost_total(&PriceTable::embedded());
        assert!(
            within(cost, 4.0),
            "part of the session has no OpenCode price, so the row is the answers priced one by one: {cost:?}"
        );
    }

    #[test]
    fn re_reading_a_child_row_replaces_its_totals() {
        let mut store = OpenCodeStore::default();
        store.apply_session(row_with_totals(
            "c1",
            Some("p1"),
            None,
            None,
            None,
            None,
            Some(totals(Some("gateway/m"), 1.0)),
        ));
        assert!(within(
            session(&store, "p1").cost_total(&PriceTable::embedded()),
            1.0
        ));
        store.apply_session(row_with_totals(
            "c1",
            Some("p1"),
            None,
            None,
            None,
            None,
            Some(totals(Some("gateway/m"), 2.0)),
        ));
        let cost = session(&store, "p1").cost_total(&PriceTable::embedded());
        assert!(within(cost, 2.0), "{cost:?}");
        assert_eq!(store.sessions().count(), 1);
    }

    #[test]
    fn a_child_first_seen_top_level_carries_its_totals_into_the_parent() {
        let mut store = OpenCodeStore::default();
        store.apply_session(row_with_totals(
            "c1",
            None,
            None,
            None,
            Some(at(10, 0)),
            None,
            Some(totals(Some("gateway/m"), 1.0)),
        ));
        assert!(within(
            session(&store, "c1").cost_total(&PriceTable::embedded()),
            1.0
        ));
        store.apply_session(row_with_totals(
            "c1",
            Some("p1"),
            None,
            None,
            Some(at(10, 0)),
            None,
            Some(totals(Some("gateway/m"), 1.5)),
        ));
        assert_eq!(store.sessions().count(), 1);
        let cost = session(&store, "p1").cost_total(&PriceTable::embedded());
        assert!(within(cost, 1.5), "{cost:?}");
    }
}
