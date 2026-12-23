use chrono::{DateTime, Utc};
use magic_island_domain::session::{AnswerRecord, Lane, SessionEvent};
use magic_island_domain::turn::{IDLE_TIMEOUT, TurnEvent};
use magic_island_pricing::{Speed, TokenUsage};

use super::record::{Counters, Meta, Turn, Usage};

const MAX_RECORDS_PER_MODEL: u64 = 1_000;

pub(crate) struct Snapshot<'a> {
    pub(crate) id: &'a str,
    pub(crate) meta: &'a Meta,
    pub(crate) usage: Option<&'a Usage>,
    pub(crate) started: Option<DateTime<Utc>>,
    pub(crate) wal: Option<DateTime<Utc>>,
    pub(crate) model_file: Option<&'a str>,
    pub(crate) active: Option<&'a [String]>,
}

struct FinishedTurn<'a> {
    key: String,
    ended: DateTime<Utc>,
    turn: &'a Turn,
}

pub(crate) fn events(snapshot: &Snapshot<'_>) -> Vec<SessionEvent> {
    let finished = finished_turns(snapshot);
    let last = finished.last();
    let mut events = header_events(snapshot, last);
    for turn in &finished {
        events.extend(turn_answers(turn).into_iter().map(SessionEvent::Answer));
    }
    events.extend(turn_events(snapshot, last));
    events
}

fn finished_turns<'a>(snapshot: &Snapshot<'a>) -> Vec<FinishedTurn<'a>> {
    let created = snapshot
        .meta
        .created_at_ms
        .and_then(DateTime::from_timestamp_millis);
    let Some(usage) = snapshot.usage else {
        return Vec::new();
    };
    usage
        .turns
        .iter()
        .enumerate()
        .filter_map(|(index, turn)| finished_turn(index, turn, created))
        .collect()
}

fn finished_turn(
    index: usize,
    turn: &Turn,
    created: Option<DateTime<Utc>>,
) -> Option<FinishedTurn<'_>> {
    let ended = turn.ended()?;
    if created.is_some_and(|created| ended < created) {
        return None;
    }
    let key = turn
        .turn_id
        .clone()
        .unwrap_or_else(|| format!("turn-{index}"));
    Some(FinishedTurn { key, ended, turn })
}

fn non_blank(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

fn header_events(snapshot: &Snapshot<'_>, last: Option<&FinishedTurn<'_>>) -> Vec<SessionEvent> {
    let mut events = Vec::new();
    let cwd = snapshot
        .meta
        .workspace_paths
        .as_ref()
        .and_then(|paths| paths.first());
    if let Some(cwd) = non_blank(cwd.map(String::as_str)) {
        events.push(SessionEvent::Cwd(cwd.to_string()));
    }
    if let Some(title) = non_blank(snapshot.meta.title.as_deref()) {
        events.push(SessionEvent::Title {
            lane: Lane::Main,
            title: title.to_string(),
        });
    }
    if let Some(model) = session_model(snapshot, last) {
        events.push(SessionEvent::Model {
            lane: Lane::Main,
            model,
        });
    }
    events
}

fn session_model(snapshot: &Snapshot<'_>, last: Option<&FinishedTurn<'_>>) -> Option<String> {
    let primary = last.and_then(|last| non_blank(last.turn.primary_model_id.as_deref()));
    non_blank(primary.or(snapshot.model_file)).map(str::to_string)
}

fn turn_answers(finished: &FinishedTurn<'_>) -> Vec<AnswerRecord> {
    let rows: Vec<(&str, &Counters)> = match &finished.turn.model_usage {
        Some(rows) => rows
            .iter()
            .map(|(model, counters)| (model.as_str(), counters))
            .collect(),
        None => non_blank(finished.turn.primary_model_id.as_deref())
            .map(|model| (model, &finished.turn.counters))
            .into_iter()
            .collect(),
    };
    rows.into_iter()
        .flat_map(|(model, counters)| model_answers(finished, model, counters))
        .collect()
}

fn model_answers(
    finished: &FinishedTurn<'_>,
    model: &str,
    counters: &Counters,
) -> Vec<AnswerRecord> {
    if !counters.has_tokens() {
        return Vec::new();
    }
    let total = counters.total_usage();
    let records = counters
        .model_calls
        .unwrap_or(1)
        .clamp(1, MAX_RECORDS_PER_MODEL);
    (0..records)
        .map(|index| AnswerRecord {
            lane: Lane::Main,
            key: format!("{}/{model}/{index}", finished.key),
            at: finished.ended,
            model: model.to_string(),
            speed: Speed::Standard,
            usage: share(&total, records, index),
            reported_cost: None,
            started: None,
            completed: None,
        })
        .collect()
}

impl Counters {
    fn total_usage(&self) -> TokenUsage {
        let cache_read = self.cached_read_tokens.unwrap_or(0);
        let cache_write = self.cache_creation_tokens.unwrap_or(0);
        TokenUsage {
            input: self
                .input_tokens
                .unwrap_or(0)
                .saturating_sub(cache_read)
                .saturating_sub(cache_write),
            output: self.output_tokens.unwrap_or(0),
            cache_read,
            cache_write_5m: cache_write,
            ..TokenUsage::default()
        }
    }
}

fn share(total: &TokenUsage, parts: u64, index: u64) -> TokenUsage {
    TokenUsage {
        input: split(total.input, parts, index),
        output: split(total.output, parts, index),
        cache_read: split(total.cache_read, parts, index),
        cache_write_5m: split(total.cache_write_5m, parts, index),
        ..TokenUsage::default()
    }
}

fn split(total: u64, parts: u64, index: u64) -> u64 {
    total / parts + u64::from(index < total % parts)
}

fn turn_events(snapshot: &Snapshot<'_>, last: Option<&FinishedTurn<'_>>) -> Vec<SessionEvent> {
    match running_since(snapshot) {
        Some(started) => running_events(started, snapshot.wal),
        None => last
            .map(|last| turn(TurnEvent::Close(last.ended)))
            .into_iter()
            .collect(),
    }
}

fn running_since(snapshot: &Snapshot<'_>) -> Option<DateTime<Utc>> {
    let started = snapshot.started?;
    let listed = snapshot
        .active
        .is_none_or(|active| active.iter().any(|id| id == snapshot.id));
    listed.then_some(started)
}

fn running_events(started: DateTime<Utc>, wal: Option<DateTime<Utc>>) -> Vec<SessionEvent> {
    let last_write = wal.map_or(started, |wal| wal.max(started));
    vec![
        SessionEvent::Hold {
            lane: Lane::Main,
            quiet_limit: Some(IDLE_TIMEOUT),
        },
        turn(TurnEvent::Open(started)),
        turn(TurnEvent::Touch(last_write)),
    ]
}

fn turn(event: TurnEvent) -> SessionEvent {
    SessionEvent::Turn {
        lane: Lane::Main,
        event,
    }
}
