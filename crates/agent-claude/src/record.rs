use std::borrow::Cow;

use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::value::RawValue;

use magic_island_pricing::{Speed, TokenUsage};

use content::{Content, Text};

mod background;
mod content;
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
struct Raw<'a> {
    #[serde(default, borrow, rename = "type")]
    kind: Cow<'a, str>,
    #[serde(default, borrow)]
    timestamp: Option<Text<'a>>,
    #[serde(default, borrow)]
    cwd: Option<Text<'a>>,
    #[serde(default, rename = "isMeta")]
    is_meta: bool,
    #[serde(default, rename = "isCompactSummary")]
    is_compact_summary: bool,
    #[serde(default, borrow, rename = "customTitle")]
    custom_title: Option<Text<'a>>,
    #[serde(default, borrow)]
    operation: Option<Text<'a>>,
    #[serde(default, borrow)]
    content: Option<&'a RawValue>,
    #[serde(default, borrow, rename = "requestId")]
    request_id: Option<Text<'a>>,
    #[serde(default, borrow)]
    message: Option<RawMessage<'a>>,
}

#[derive(Deserialize)]
struct RawMessage<'a> {
    #[serde(default, borrow)]
    id: Option<Text<'a>>,
    #[serde(default, borrow)]
    model: Option<Text<'a>>,
    #[serde(default, borrow)]
    stop_reason: Option<Text<'a>>,
    #[serde(default, borrow)]
    usage: Option<RawUsage<'a>>,
    #[serde(default, borrow)]
    content: Option<&'a RawValue>,
}

#[derive(Default, Deserialize)]
struct RawUsage<'a> {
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
    #[serde(default, borrow)]
    speed: Option<Text<'a>>,
}

#[derive(Default, Deserialize)]
struct RawCacheCreation {
    #[serde(default)]
    ephemeral_5m_input_tokens: u64,
    #[serde(default)]
    ephemeral_1h_input_tokens: u64,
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
    let mut raw: Raw<'_> =
        serde_json::from_str(line).map_err(|err| RecordError(err.to_string()))?;
    let cwd = raw.cwd.take().map(Text::into_owned);
    let at = raw
        .timestamp
        .as_ref()
        .and_then(|timestamp| DateTime::parse_from_rfc3339(timestamp.as_str()).ok())
        .map(|timestamp| timestamp.with_timezone(&Utc));
    let mut tasks = TaskChanges::default();
    let record = match raw.kind.as_ref() {
        "assistant" => assistant(raw, at),
        "user" => {
            let content = Content::read(raw.message.as_ref().and_then(|message| message.content));
            tasks = background::user_task_changes(&content);
            user(&raw, &content, at)
        }
        "queue-operation" => {
            tasks = background::queued_task_changes(
                raw.operation.as_ref().map(Text::as_str),
                &Content::read(raw.content),
            );
            ClaudeRecord::Ignored { at }
        }
        "custom-title" => match raw.custom_title {
            Some(title) => ClaudeRecord::Title(title.into_owned()),
            None => ClaudeRecord::Ignored { at },
        },
        _ => ClaudeRecord::Ignored { at },
    };
    Ok(ClaudeLine { cwd, record, tasks })
}

fn assistant(raw: Raw<'_>, at: Option<DateTime<Utc>>) -> ClaudeRecord {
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
                message_id: message_id.into_owned(),
                request_id: raw.request_id.map(Text::into_owned),
                model: model.into_owned(),
                stop_reason: stop_reason.map(Text::into_owned),
                usage: TokenUsage {
                    input: usage.input_tokens,
                    output: usage.output_tokens,
                    cache_read: usage.cache_read_input_tokens,
                    cache_write_5m,
                    cache_write_1h,
                },
                speed: if usage.speed.as_ref().map(Text::as_str) == Some("fast") {
                    Speed::Fast
                } else {
                    Speed::Standard
                },
            })
        }
        _ => ClaudeRecord::Ignored { at },
    }
}

fn user(raw: &Raw<'_>, content: &Content<'_>, at: Option<DateTime<Utc>>) -> ClaudeRecord {
    let Some(at) = at else {
        return ClaudeRecord::Ignored { at: None };
    };
    if raw.is_meta || raw.is_compact_summary {
        return ClaudeRecord::Ignored { at: Some(at) };
    }
    let texts = content.texts();
    if texts.iter().any(|text| text.starts_with(INTERRUPT_PREFIX)) {
        return ClaudeRecord::Interrupt { at };
    }
    if content.has_tool_result() {
        return ClaudeRecord::ToolResult { at };
    }
    if texts.first().is_some_and(|text| {
        COMMAND_PREFIXES
            .iter()
            .any(|prefix| text.starts_with(prefix))
    }) {
        return ClaudeRecord::Ignored { at: Some(at) };
    }
    ClaudeRecord::Prompt { at }
}

#[cfg(test)]
mod tests;
