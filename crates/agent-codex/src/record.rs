use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde::de::IgnoredAny;

use magic_island_core::pricing::{Speed, TokenUsage};

#[derive(Clone, Debug, PartialEq)]
pub struct CodexMeta {
    pub id: String,
    pub cwd: Option<String>,
    pub parent: Option<String>,
    pub agent_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CodexRecord {
    Meta(CodexMeta),
    TurnContext {
        at: DateTime<Utc>,
        model: String,
        speed: Speed,
    },
    TaskStarted {
        at: DateTime<Utc>,
    },
    TaskEnded {
        at: DateTime<Utc>,
    },
    Input {
        at: DateTime<Utc>,
    },
    Usage {
        at: DateTime<Utc>,
        response_id: String,
        usage: TokenUsage,
    },
    Ignored,
}

#[derive(Debug)]
pub struct RecordError(String);

impl std::fmt::Display for RecordError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "invalid record: {}", self.0)
    }
}

impl std::error::Error for RecordError {}

impl From<serde_json::Error> for RecordError {
    fn from(err: serde_json::Error) -> Self {
        Self(err.to_string())
    }
}

#[derive(Deserialize)]
struct RawLine {
    #[serde(rename = "type")]
    kind: Option<String>,
    timestamp: Option<String>,
    payload: Option<Payload>,
}

#[derive(Default, Deserialize)]
struct Payload {
    #[serde(rename = "type")]
    kind: Option<String>,
    role: Option<String>,
    id: Option<String>,
    cwd: Option<String>,
    parent_thread_id: Option<String>,
    agent_nickname: Option<String>,
    source: Option<Source>,
    model: Option<String>,
    service_tier: Option<String>,
    response_id: Option<String>,
    usage: Option<RawUsage>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Source {
    Subagent { subagent: Subagent },
    Other(IgnoredAny),
}

#[derive(Deserialize)]
struct Subagent {
    thread_spawn: Option<ThreadSpawn>,
    other: Option<String>,
}

#[derive(Deserialize)]
struct ThreadSpawn {
    parent_thread_id: Option<String>,
    agent_path: Option<String>,
}

#[derive(Deserialize)]
struct RawUsage {
    input_tokens: Option<u64>,
    cached_input_tokens: Option<u64>,
    cache_write_input_tokens: Option<u64>,
    output_tokens: Option<u64>,
}

pub fn parse_line(line: &str) -> Result<CodexRecord, RecordError> {
    if !line.trim_start().starts_with('{') {
        return serde_json::from_str::<IgnoredAny>(line)
            .map(|_| CodexRecord::Ignored)
            .map_err(RecordError::from);
    }
    let RawLine {
        kind,
        timestamp,
        payload,
    } = serde_json::from_str(line)?;
    let payload = payload.unwrap_or_default();
    match kind.as_deref() {
        Some("session_meta") => session_meta(payload),
        Some("turn_context") => turn_context(timestamp_of(timestamp)?, payload),
        Some("event_msg") => event_msg(timestamp, payload),
        Some("response_item") => response_item(timestamp, payload),
        Some("token_usage_record") => token_usage(timestamp, payload),
        _ => Ok(CodexRecord::Ignored),
    }
}

fn session_meta(payload: Payload) -> Result<CodexRecord, RecordError> {
    let id = present(payload.id).ok_or_else(|| missing("id"))?;
    let (parent, agent_name) = match payload.source {
        Some(Source::Subagent { subagent }) => (
            parent_of(payload.parent_thread_id, &subagent),
            agent_name_of(payload.agent_nickname, &subagent),
        ),
        _ => (None, None),
    };
    Ok(CodexRecord::Meta(CodexMeta {
        id,
        cwd: present(payload.cwd),
        parent,
        agent_name,
    }))
}

fn parent_of(parent_thread_id: Option<String>, subagent: &Subagent) -> Option<String> {
    present(parent_thread_id).or_else(|| subagent.thread_spawn_parent())
}

fn agent_name_of(nickname: Option<String>, subagent: &Subagent) -> Option<String> {
    present(nickname)
        .or_else(|| subagent.thread_spawn_name())
        .or_else(|| present(subagent.other.clone()))
}

impl Subagent {
    fn thread_spawn_parent(&self) -> Option<String> {
        self.thread_spawn
            .as_ref()
            .and_then(|spawn| present(spawn.parent_thread_id.clone()))
    }

    fn thread_spawn_name(&self) -> Option<String> {
        self.thread_spawn
            .as_ref()
            .and_then(|spawn| spawn.agent_path.as_deref())
            .and_then(last_segment)
    }
}

fn last_segment(path: &str) -> Option<String> {
    path.rsplit('/')
        .find(|segment| !segment.is_empty())
        .map(str::to_string)
}

fn turn_context(at: DateTime<Utc>, payload: Payload) -> Result<CodexRecord, RecordError> {
    let model = present(payload.model).ok_or_else(|| missing("model"))?;
    Ok(CodexRecord::TurnContext {
        at,
        model,
        speed: speed_of(payload.service_tier.as_deref()),
    })
}

fn speed_of(tier: Option<&str>) -> Speed {
    match tier {
        Some("fast" | "priority") => Speed::Fast,
        _ => Speed::Standard,
    }
}

fn event_msg(timestamp: Option<String>, payload: Payload) -> Result<CodexRecord, RecordError> {
    match payload.kind.as_deref() {
        Some("task_started") => Ok(CodexRecord::TaskStarted {
            at: timestamp_of(timestamp)?,
        }),
        Some("task_complete" | "turn_aborted") => Ok(CodexRecord::TaskEnded {
            at: timestamp_of(timestamp)?,
        }),
        _ => Ok(CodexRecord::Ignored),
    }
}

fn response_item(timestamp: Option<String>, payload: Payload) -> Result<CodexRecord, RecordError> {
    if !is_input(&payload) {
        return Ok(CodexRecord::Ignored);
    }
    Ok(CodexRecord::Input {
        at: timestamp_of(timestamp)?,
    })
}

fn is_input(payload: &Payload) -> bool {
    let is_user_message =
        payload.kind.as_deref() == Some("message") && payload.role.as_deref() == Some("user");
    let is_tool_output = matches!(
        payload.kind.as_deref(),
        Some("function_call_output" | "custom_tool_call_output")
    );
    is_user_message || is_tool_output
}

fn token_usage(timestamp: Option<String>, payload: Payload) -> Result<CodexRecord, RecordError> {
    let response_id = present(payload.response_id).ok_or_else(|| missing("response_id"))?;
    let usage = payload.usage.ok_or_else(|| missing("usage"))?;
    Ok(CodexRecord::Usage {
        at: timestamp_of(timestamp)?,
        response_id,
        usage: usage.into_token_usage(),
    })
}

impl RawUsage {
    fn into_token_usage(self) -> TokenUsage {
        let [prompt, cache_read, cache_write, output] = [
            self.input_tokens,
            self.cached_input_tokens,
            self.cache_write_input_tokens,
            self.output_tokens,
        ]
        .map(|count| count.unwrap_or(0));
        TokenUsage {
            input: prompt
                .saturating_sub(cache_read)
                .saturating_sub(cache_write),
            output,
            cache_read,
            cache_write_5m: cache_write,
            cache_write_1h: 0,
        }
    }
}

fn timestamp_of(text: Option<String>) -> Result<DateTime<Utc>, RecordError> {
    text.as_deref()
        .and_then(|text| DateTime::parse_from_rfc3339(text).ok())
        .map(|at| at.with_timezone(&Utc))
        .ok_or_else(|| missing("timestamp"))
}

fn present(text: Option<String>) -> Option<String> {
    text.filter(|text| !text.is_empty())
}

fn missing(field: &str) -> RecordError {
    RecordError(format!("no valid {field}"))
}

#[cfg(test)]
mod tests;
