use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, TimeDelta, Utc};
use serde_json::Value;
use serde_json::value::RawValue;

use magic_island_domain::session::{
    AnswerRecord, Lane, Provider, Session, SessionEvent, SessionTotals,
};
use magic_island_domain::turn::TurnEvent;
use magic_island_pricing::{Speed, TokenUsage};

use crate::{BusyRun, OpenCodeActivity, quiet_limit};

#[derive(Clone, Debug, PartialEq)]
pub struct OpenCodeAnswer {
    pub session_id: String,
    pub message_id: String,
    pub at: DateTime<Utc>,
    pub completed: Option<DateTime<Utc>>,
    pub model: String,
    pub usage: TokenUsage,
    pub reported_cost: f64,
    pub aborted: bool,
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

fn is_aborted(error: Option<&Value>) -> bool {
    error
        .and_then(|error| error.get("type"))
        .and_then(Value::as_str)
        == Some("aborted")
}

struct AnswerFields {
    time: Option<Value>,
    model: Option<Value>,
    tokens: Option<Value>,
    cost: Option<Value>,
    error: Option<Value>,
}

impl AnswerFields {
    fn parse(data: &[u8]) -> Option<AnswerFields> {
        let mut raw: BTreeMap<String, &RawValue> = serde_json::from_slice(data).ok()?;
        let mut field = |name: &str| {
            raw.remove(name)
                .and_then(|raw| serde_json::from_str::<Value>(raw.get()).ok())
        };
        Some(AnswerFields {
            time: field("time"),
            model: field("model"),
            tokens: field("tokens"),
            cost: field("cost"),
            error: field("error"),
        })
    }
}

pub fn parse_session_model(data: &str) -> Option<String> {
    serde_json::from_str::<Value>(data)
        .ok()
        .and_then(|model| model_name(&model))
}

pub fn parse_answer(
    session_id: &str,
    message_id: &str,
    data: impl AsRef<[u8]>,
) -> Option<OpenCodeAnswer> {
    let fields = AnswerFields::parse(data.as_ref())?;
    let time = fields.time.as_ref().filter(|time| time.is_object())?;
    let at = timestamp(time.get("created"))?;
    let name = model_name(fields.model.as_ref()?)?;
    let tokens = fields.tokens.as_ref().filter(|tokens| tokens.is_object());
    let usage = TokenUsage {
        input: token_count(tokens, &["input"]),
        output: token_count(tokens, &["output"]) + token_count(tokens, &["reasoning"]),
        cache_read: token_count(tokens, &["cache", "read"]),
        cache_write_5m: token_count(tokens, &["cache", "write"]),
        cache_write_1h: 0,
    };
    let reported_cost = fields
        .cost
        .as_ref()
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
        aborted: is_aborted(fields.error.as_ref()),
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

pub(crate) fn row_is_busy(busy: Option<DateTime<Utc>>, idle: Option<DateTime<Utc>>) -> bool {
    busy.is_some_and(|busy| idle.is_none_or(|idle| idle < busy))
}

fn abort_ends(run: LastRun, aborted: DateTime<Utc>) -> bool {
    let (busy, idle) = run;
    row_is_busy(busy, idle) && busy.is_some_and(|busy| busy <= aborted)
}

fn ended_by_abort(lane: Lane, aborted: DateTime<Utc>) -> Vec<SessionEvent> {
    vec![
        SessionEvent::Turn {
            lane: lane.clone(),
            event: TurnEvent::Close(aborted),
        },
        SessionEvent::Hold {
            lane,
            quiet_limit: None,
        },
    ]
}

fn non_empty(text: Option<&str>) -> Option<&str> {
    text.filter(|text| !text.is_empty())
}

fn reported_cost(cost: f64) -> Option<f64> {
    (cost.is_finite() && cost > 0.0).then_some(cost)
}

fn touch(lane: Lane, at: DateTime<Utc>) -> SessionEvent {
    SessionEvent::Turn {
        lane,
        event: TurnEvent::Touch(at),
    }
}

pub fn answer_events(answer: &OpenCodeAnswer, child: Option<&str>) -> Vec<SessionEvent> {
    let mut events = vec![
        SessionEvent::Answer(AnswerRecord {
            lane: Lane::Main,
            key: answer.message_id.clone(),
            at: answer.at,
            model: answer.model.clone(),
            speed: Speed::Standard,
            usage: answer.usage,
            reported_cost: reported_cost(answer.reported_cost),
            started: Some(answer.at),
            completed: answer.completed,
        }),
        SessionEvent::Model {
            lane: Lane::Main,
            model: answer.model.clone(),
        },
        touch(Lane::Main, answer.at),
    ];
    if let Some(child) = child {
        events.push(SessionEvent::SubSessionAnswer {
            child: child.to_string(),
            key: answer.message_id.clone(),
        });
        events.push(touch(Lane::Child(child.to_string()), answer.at));
    }
    events
}

fn busy_event(lane: &Lane, busy: DateTime<Utc>, restarts: bool) -> SessionEvent {
    if restarts {
        SessionEvent::RestartTurn {
            lane: lane.clone(),
            at: busy,
        }
    } else {
        SessionEvent::Turn {
            lane: lane.clone(),
            event: TurnEvent::Open(busy),
        }
    }
}

fn child_lane(child: Option<&str>) -> Lane {
    child.map_or(Lane::Main, |child| Lane::Child(child.to_string()))
}

fn row_events(
    row: &OpenCodeSessionRow,
    lane: Lane,
    restarts: bool,
    quiet_limit: Option<TimeDelta>,
) -> Vec<SessionEvent> {
    let mut events = vec![SessionEvent::Totals {
        lane: lane.clone(),
        totals: row.totals.clone(),
    }];
    if let Some(title) = non_empty(row.title.as_deref()) {
        events.push(SessionEvent::Title {
            lane: lane.clone(),
            title: title.to_string(),
        });
    }
    if let (Lane::Main, Some(directory)) = (&lane, non_empty(row.directory.as_deref())) {
        events.push(SessionEvent::Cwd(directory.to_string()));
    }
    if let Some(busy) = row.busy {
        events.push(busy_event(&lane, busy, restarts));
        if let Some(idle) = row.idle.filter(|idle| *idle >= busy) {
            events.push(SessionEvent::Turn {
                lane: lane.clone(),
                event: TurnEvent::Close(idle),
            });
        }
    }
    events.push(SessionEvent::Hold { lane, quiet_limit });
    events
}

#[derive(Debug, Default)]
pub struct OpenCodeStore {
    sessions: BTreeMap<String, Session>,
    parents: HashMap<String, String>,
    known: HashMap<String, LastRun>,
    aborted: HashMap<String, DateTime<Utc>>,
    tools_running: HashSet<String>,
}

impl OpenCodeStore {
    pub fn clear(&mut self) {
        self.sessions.clear();
        self.parents.clear();
        self.known.clear();
        self.aborted.clear();
        self.tools_running.clear();
    }

    pub fn busy_runs(&self) -> Vec<BusyRun> {
        let mut runs = Vec::new();
        for (id, (busy, idle)) in &self.known {
            let Some(since) = busy.filter(|_| row_is_busy(*busy, *idle)) else {
                continue;
            };
            runs.push(BusyRun {
                id: id.clone(),
                since,
            });
        }
        runs
    }

    fn quiet_limit(&self, id: &str) -> TimeDelta {
        quiet_limit(self.tools_running.contains(id))
    }

    pub(crate) fn is_busy(&self, id: &str) -> bool {
        self.known
            .get(id)
            .is_some_and(|(busy, idle)| row_is_busy(*busy, *idle))
    }

    pub fn apply_session(&mut self, row: OpenCodeSessionRow) {
        let row = self.with_abort(row);
        let parent = row
            .parent_id
            .as_deref()
            .filter(|parent| *parent != row.id)
            .map(|parent| self.resolve_parent(parent));
        let previous = self.known.insert(row.id.clone(), (row.busy, row.idle));
        let restarts = restarts_after(previous, row.busy);
        let held_for = row_is_busy(row.busy, row.idle).then(|| self.quiet_limit(&row.id));
        let (target, lane) = match parent {
            Some(parent) => {
                self.adopt_child(&row.id, &parent);
                (parent, Lane::Child(row.id.clone()))
            }
            None => (row.id.clone(), Lane::Main),
        };
        self.entry(&target)
            .apply_events(row_events(&row, lane, restarts, held_for));
    }

    fn adopt_child(&mut self, child_id: &str, parent: &str) {
        self.parents
            .insert(child_id.to_string(), parent.to_string());
        if let Some(child) = self.sessions.remove(child_id) {
            self.entry(parent).absorb(&child);
        }
    }

    fn with_abort(&self, row: OpenCodeSessionRow) -> OpenCodeSessionRow {
        match self.aborted.get(&row.id) {
            Some(&aborted) if abort_ends((row.busy, row.idle), aborted) => OpenCodeSessionRow {
                idle: Some(aborted),
                ..row
            },
            _ => row,
        }
    }

    pub fn apply_answer(&mut self, answer: OpenCodeAnswer) {
        let id = answer.session_id.clone();
        let parent = self.resolve_parent(&id);
        let child = (parent != id).then_some(id.as_str());
        let mut events = answer_events(&answer, child);
        if let Some(aborted) = answer.completed.filter(|_| answer.aborted) {
            events.extend(self.end_aborted_run(&id, aborted, child_lane(child)));
        }
        self.entry(&parent).apply_events(events);
    }

    fn end_aborted_run(
        &mut self,
        id: &str,
        aborted: DateTime<Utc>,
        lane: Lane,
    ) -> Vec<SessionEvent> {
        let latest = self.aborted.entry(id.to_string()).or_insert(aborted);
        *latest = (*latest).max(aborted);
        let Some(run) = self.known.get_mut(id) else {
            return Vec::new();
        };
        if !abort_ends(*run, aborted) {
            return Vec::new();
        }
        run.1 = Some(aborted);
        ended_by_abort(lane, aborted)
    }

    pub fn apply_activity(&mut self, activity: OpenCodeActivity) {
        let id = activity.session_id;
        if activity.tool_running {
            self.tools_running.insert(id.clone());
        } else {
            self.tools_running.remove(&id);
        }
        let parent = self.resolve_parent(&id);
        let child = (parent != id).then_some(id.as_str());
        let lane = child_lane(child);
        let mut events = Vec::new();
        if let Some(last_part) = activity.last_part {
            events.push(touch(Lane::Main, last_part));
            if child.is_some() {
                events.push(touch(lane.clone(), last_part));
            }
        }
        if self.is_busy(&id) {
            events.push(SessionEvent::Hold {
                lane,
                quiet_limit: Some(self.quiet_limit(&id)),
            });
        }
        self.entry(&parent).apply_events(events);
    }

    pub fn sessions(&self) -> impl Iterator<Item = &Session> {
        self.sessions.values()
    }

    pub fn forget_inactive(&mut self, before: DateTime<Utc>, now: DateTime<Utc>) -> usize {
        let stale: Vec<String> = self
            .sessions
            .values()
            .filter(|session| session.is_stale(before, now))
            .map(|session| session.id().to_string())
            .collect();
        for id in &stale {
            self.sessions.remove(id);
            self.known.remove(id);
            self.parents.remove(id);
        }
        for session in self.sessions.values_mut() {
            session.forget_answers_before(before);
        }
        self.parents
            .retain(|_, parent| self.sessions.contains_key(parent));
        self.known
            .retain(|id, _| self.sessions.contains_key(id) || self.parents.contains_key(id));
        self.aborted.retain(|id, _| self.known.contains_key(id));
        self.tools_running.retain(|id| self.known.contains_key(id));
        self.parents.shrink_to_fit();
        self.known.shrink_to_fit();
        self.aborted.shrink_to_fit();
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
mod tests;
