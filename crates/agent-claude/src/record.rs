use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::Value;

use magic_island_core::pricing::{Speed, TokenUsage};

mod background;
pub use background::TaskChanges;

#[derive(Clone, Debug, PartialEq)]
pub struct ClaudeLine {
    pub cwd: Option<String>,
    pub record: ClaudeRecord,
    pub tasks: TaskChanges,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ClaudeRecord {
    Prompt { at: DateTime<Utc> },
    ToolResult { at: DateTime<Utc> },
    Interrupt { at: DateTime<Utc> },
    Assistant(AssistantMessage),
    Title(String),
    Ignored { at: Option<DateTime<Utc>> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct AssistantMessage {
    pub at: DateTime<Utc>,
    pub message_id: String,
    pub request_id: Option<String>,
    pub model: String,
    pub stop_reason: Option<String>,
    pub usage: TokenUsage,
    pub speed: Speed,
}

#[derive(Debug)]
pub struct RecordError(String);

impl std::fmt::Display for RecordError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "invalid record: {}", self.0)
    }
}

impl std::error::Error for RecordError {}

const INTERRUPT_PREFIX: &str = "[Request interrupted by user";

const COMMAND_PREFIXES: [&str; 4] = [
    "<local-command-",
    "<command-name>",
    "<command-message>",
    "<command-args>",
];

#[derive(Deserialize)]
struct Raw {
    #[serde(default, rename = "type")]
    kind: String,
    #[serde(default)]
    timestamp: Option<String>,
    #[serde(default)]
    cwd: Option<String>,
    #[serde(default, rename = "isMeta")]
    is_meta: bool,
    #[serde(default, rename = "isCompactSummary")]
    is_compact_summary: bool,
    #[serde(default, rename = "customTitle")]
    custom_title: Option<String>,
    #[serde(default)]
    operation: Option<String>,
    #[serde(default)]
    content: Option<Value>,
    #[serde(default, rename = "requestId")]
    request_id: Option<String>,
    #[serde(default)]
    message: Option<RawMessage>,
}

#[derive(Deserialize)]
struct RawMessage {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    stop_reason: Option<String>,
    #[serde(default)]
    usage: Option<RawUsage>,
    #[serde(default)]
    content: Option<Value>,
}

#[derive(Default, Deserialize)]
struct RawUsage {
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
    #[serde(default)]
    cache_read_input_tokens: u64,
    #[serde(default)]
    cache_creation_input_tokens: u64,
    #[serde(default)]
    cache_creation: Option<RawCacheCreation>,
    #[serde(default)]
    speed: Option<String>,
}

#[derive(Default, Deserialize)]
struct RawCacheCreation {
    #[serde(default)]
    ephemeral_5m_input_tokens: u64,
    #[serde(default)]
    ephemeral_1h_input_tokens: u64,
}

struct UserContent<'a> {
    texts: Vec<&'a str>,
    has_tool_result: bool,
}

pub fn parse_line(line: &str) -> Result<ClaudeLine, RecordError> {
    let line = line.strip_prefix('\u{feff}').unwrap_or(line);
    if line.trim().is_empty() {
        return Ok(ClaudeLine {
            cwd: None,
            record: ClaudeRecord::Ignored { at: None },
            tasks: TaskChanges::default(),
        });
    }
    let mut raw: Raw = serde_json::from_str(line).map_err(|err| RecordError(err.to_string()))?;
    let cwd = raw.cwd.take();
    let at = raw
        .timestamp
        .as_deref()
        .and_then(|timestamp| DateTime::parse_from_rfc3339(timestamp).ok())
        .map(|timestamp| timestamp.with_timezone(&Utc));
    let tasks = task_changes(&raw);
    let record = match raw.kind.as_str() {
        "assistant" => assistant(raw, at),
        "user" => user(raw, at),
        "custom-title" => match raw.custom_title {
            Some(title) => ClaudeRecord::Title(title),
            None => ClaudeRecord::Ignored { at },
        },
        _ => ClaudeRecord::Ignored { at },
    };
    Ok(ClaudeLine { cwd, record, tasks })
}

fn task_changes(raw: &Raw) -> TaskChanges {
    match raw.kind.as_str() {
        "user" => background::user_task_changes(
            raw.message
                .as_ref()
                .and_then(|message| message.content.as_ref()),
        ),
        "queue-operation" => {
            background::queued_task_changes(raw.operation.as_deref(), raw.content.as_ref())
        }
        _ => TaskChanges::default(),
    }
}

fn assistant(raw: Raw, at: Option<DateTime<Utc>>) -> ClaudeRecord {
    match (raw.message, at) {
        (
            Some(RawMessage {
                id: Some(message_id),
                model: Some(model),
                stop_reason,
                usage,
                ..
            }),
            Some(at),
        ) => {
            let usage = usage.unwrap_or_default();
            let (cache_write_5m, cache_write_1h) = match usage.cache_creation {
                Some(cache_creation) => (
                    cache_creation.ephemeral_5m_input_tokens,
                    cache_creation.ephemeral_1h_input_tokens,
                ),
                None => (usage.cache_creation_input_tokens, 0),
            };
            ClaudeRecord::Assistant(AssistantMessage {
                at,
                message_id,
                request_id: raw.request_id,
                model,
                stop_reason,
                usage: TokenUsage {
                    input: usage.input_tokens,
                    output: usage.output_tokens,
                    cache_read: usage.cache_read_input_tokens,
                    cache_write_5m,
                    cache_write_1h,
                },
                speed: if usage.speed.as_deref() == Some("fast") {
                    Speed::Fast
                } else {
                    Speed::Standard
                },
            })
        }
        _ => ClaudeRecord::Ignored { at },
    }
}

fn user(raw: Raw, at: Option<DateTime<Utc>>) -> ClaudeRecord {
    let Some(at) = at else {
        return ClaudeRecord::Ignored { at: None };
    };
    if raw.is_meta || raw.is_compact_summary {
        return ClaudeRecord::Ignored { at: Some(at) };
    }
    let content_value = raw.message.and_then(|message| message.content);
    let content = read_user_content(content_value.as_ref());
    if content
        .texts
        .iter()
        .any(|text| text.starts_with(INTERRUPT_PREFIX))
    {
        return ClaudeRecord::Interrupt { at };
    }
    if content.has_tool_result {
        return ClaudeRecord::ToolResult { at };
    }
    if content.texts.first().is_some_and(|text| {
        COMMAND_PREFIXES
            .iter()
            .any(|prefix| text.starts_with(prefix))
    }) {
        return ClaudeRecord::Ignored { at: Some(at) };
    }
    ClaudeRecord::Prompt { at }
}

fn read_user_content(content: Option<&Value>) -> UserContent<'_> {
    match content {
        Some(Value::String(text)) => UserContent {
            texts: vec![text.as_str()],
            has_tool_result: false,
        },
        Some(Value::Array(blocks)) => {
            let mut texts = Vec::new();
            let mut has_tool_result = false;
            for block in blocks {
                match block.get("type").and_then(Value::as_str) {
                    Some("text") => {
                        if let Some(Value::String(text)) = block.get("text") {
                            texts.push(text.as_str());
                        }
                    }
                    Some("tool_result") => has_tool_result = true,
                    _ => {}
                }
            }
            UserContent {
                texts,
                has_tool_result,
            }
        }
        _ => UserContent {
            texts: Vec::new(),
            has_tool_result: false,
        },
    }
}

#[cfg(test)]
mod tests;
