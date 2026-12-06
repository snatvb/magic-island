use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::Value;

use magic_island_core::pricing::{Speed, TokenUsage};

#[derive(Clone, Debug, PartialEq)]
pub struct ClaudeLine {
    pub cwd: Option<String>,
    pub record: ClaudeRecord,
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
        });
    }
    let mut raw: Raw = serde_json::from_str(line).map_err(|err| RecordError(err.to_string()))?;
    let cwd = raw.cwd.take();
    let at = raw
        .timestamp
        .as_deref()
        .and_then(|timestamp| DateTime::parse_from_rfc3339(timestamp).ok())
        .map(|timestamp| timestamp.with_timezone(&Utc));
    let record = match raw.kind.as_str() {
        "assistant" => assistant(raw, at),
        "user" => user(raw, at),
        "custom-title" => match raw.custom_title {
            Some(title) => ClaudeRecord::Title(title),
            None => ClaudeRecord::Ignored { at },
        },
        _ => ClaudeRecord::Ignored { at },
    };
    Ok(ClaudeLine { cwd, record })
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
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../tests/fixtures/records.jsonl");

    fn parse(line: &str) -> ClaudeRecord {
        parse_line(line).expect("line parses").record
    }

    fn at(minute: u32, second: u32) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(&format!("2026-11-30T10:{minute:02}:{second:02}.000Z"))
            .unwrap()
            .with_timezone(&Utc)
    }

    fn assistant_fixture_line(index: usize) -> AssistantMessage {
        match parse(FIXTURE.lines().nth(index).unwrap()) {
            ClaudeRecord::Assistant(message) => message,
            other => panic!("expected assistant, got {other:?}"),
        }
    }

    #[test]
    fn fixture_kinds_match_in_order() {
        let lines: Vec<&str> = FIXTURE.lines().collect();
        assert_eq!(lines.len(), 13);
        let records: Vec<Result<ClaudeLine, RecordError>> =
            lines.iter().map(|line| parse_line(line)).collect();
        let first = records[0].as_ref().expect("line 1 parses");
        assert_eq!(first.cwd.as_deref(), Some("J:\\proj\\demo"));
        assert_eq!(first.record, ClaudeRecord::Prompt { at: at(0, 0) });
        let first_assistant = &records[1].as_ref().unwrap();
        assert_eq!(first_assistant.cwd.as_deref(), Some("J:\\proj\\demo"));
        assert!(matches!(first_assistant.record, ClaudeRecord::Assistant(_)));
        assert_eq!(
            records[2].as_ref().unwrap().record,
            ClaudeRecord::ToolResult { at: at(0, 6) }
        );
        assert!(matches!(
            records[3].as_ref().unwrap().record,
            ClaudeRecord::Assistant(_)
        ));
        assert_eq!(
            records[4].as_ref().unwrap().record,
            ClaudeRecord::Title("Demo thread".to_string())
        );
        assert_eq!(
            records[5].as_ref().unwrap().record,
            ClaudeRecord::Ignored { at: Some(at(1, 0)) }
        );
        assert_eq!(
            records[6].as_ref().unwrap().record,
            ClaudeRecord::Ignored { at: Some(at(1, 1)) }
        );
        assert_eq!(
            records[7].as_ref().unwrap().record,
            ClaudeRecord::Interrupt { at: at(1, 2) }
        );
        assert_eq!(
            records[8].as_ref().unwrap().record,
            ClaudeRecord::Prompt { at: at(1, 3) }
        );
        assert_eq!(
            records[9].as_ref().unwrap().record,
            ClaudeRecord::Ignored { at: Some(at(1, 4)) }
        );
        assert_eq!(
            records[10].as_ref().unwrap().record,
            ClaudeRecord::Ignored { at: Some(at(1, 5)) }
        );
        assert_eq!(
            records[11].as_ref().unwrap().record,
            ClaudeRecord::Ignored { at: None }
        );
        assert!(records[12].is_err());
    }

    #[test]
    fn assistant_with_cache_creation_object_uses_its_fields() {
        let message = assistant_fixture_line(1);
        assert_eq!(
            message.usage,
            TokenUsage {
                input: 10,
                output: 20,
                cache_read: 300,
                cache_write_5m: 30,
                cache_write_1h: 10,
            }
        );
        assert_eq!(message.stop_reason.as_deref(), Some("tool_use"));
        assert_eq!(message.request_id.as_deref(), Some("req_1"));
        assert_eq!(message.model, "claude-opus-5-5");
        assert_eq!(message.message_id, "msg_1");
        assert_eq!(message.speed, Speed::Standard);
        assert_eq!(message.at, at(0, 5));
    }

    #[test]
    fn assistant_without_cache_creation_object_falls_back_to_total() {
        let message = assistant_fixture_line(3);
        assert_eq!(
            message.usage,
            TokenUsage {
                input: 5,
                output: 7,
                cache_read: 0,
                cache_write_5m: 11,
                cache_write_1h: 0,
            }
        );
        assert_eq!(message.speed, Speed::Fast);
        assert_eq!(message.request_id.as_deref(), Some("req_2"));
    }

    #[test]
    fn assistant_without_request_id_is_none() {
        let message = match parse(
            r#"{"type":"assistant","timestamp":"2026-11-30T10:00:00.000Z","message":{"id":"m","model":"x"}}"#,
        ) {
            ClaudeRecord::Assistant(message) => message,
            other => panic!("expected assistant, got {other:?}"),
        };
        assert_eq!(message.request_id, None);
        assert_eq!(
            message.usage,
            TokenUsage {
                input: 0,
                output: 0,
                cache_read: 0,
                cache_write_5m: 0,
                cache_write_1h: 0,
            }
        );
        assert_eq!(message.speed, Speed::Standard);
    }

    #[test]
    fn assistant_with_null_stop_reason_is_none() {
        let message = match parse(
            r#"{"type":"assistant","timestamp":"2026-11-30T10:00:00.000Z","message":{"id":"m","model":"x","stop_reason":null}}"#,
        ) {
            ClaudeRecord::Assistant(message) => message,
            other => panic!("expected assistant, got {other:?}"),
        };
        assert_eq!(message.stop_reason, None);
    }

    #[test]
    fn assistant_missing_model_is_ignored() {
        assert_eq!(
            parse(
                r#"{"type":"assistant","timestamp":"2026-11-30T10:00:00.000Z","message":{"id":"m","stop_reason":"end_turn"}}"#
            ),
            ClaudeRecord::Ignored { at: Some(at(0, 0)) }
        );
    }

    #[test]
    fn assistant_with_malformed_timestamp_is_ignored_without_time() {
        assert_eq!(
            parse(
                r#"{"type":"assistant","timestamp":"not a date","message":{"id":"m","model":"x"}}"#
            ),
            ClaudeRecord::Ignored { at: None }
        );
    }

    #[test]
    fn user_with_empty_content_array_is_prompt() {
        assert_eq!(
            parse(
                r#"{"type":"user","timestamp":"2026-11-30T10:00:00.000Z","message":{"role":"user","content":[]}}"#
            ),
            ClaudeRecord::Prompt { at: at(0, 0) }
        );
    }

    #[test]
    fn user_with_interrupt_string_is_interrupt() {
        assert_eq!(
            parse(
                r#"{"type":"user","timestamp":"2026-11-30T10:00:00.000Z","message":{"role":"user","content":"[Request interrupted by user]"}}"#
            ),
            ClaudeRecord::Interrupt { at: at(0, 0) }
        );
    }

    #[test]
    fn compact_summary_line_is_ignored() {
        assert_eq!(
            parse(
                r#"{"type":"user","timestamp":"2026-11-30T10:00:00.000Z","isCompactSummary":true,"message":{"role":"user","content":"This session is being continued"}}"#
            ),
            ClaudeRecord::Ignored { at: Some(at(0, 0)) }
        );
    }

    #[test]
    fn line_with_utf8_bom_is_parsed() {
        assert_eq!(
            parse(
                "\u{feff}{\"type\":\"user\",\"timestamp\":\"2026-11-30T10:00:00.000Z\",\"message\":{\"role\":\"user\",\"content\":\"hello\"}}"
            ),
            ClaudeRecord::Prompt { at: at(0, 0) }
        );
    }

    #[test]
    fn interrupt_in_a_later_text_block_is_interrupt() {
        assert_eq!(
            parse(
                r#"{"type":"user","timestamp":"2026-11-30T10:00:00.000Z","message":{"role":"user","content":[{"type":"text","text":"hello"},{"type":"text","text":"[Request interrupted by user]"}]}}"#
            ),
            ClaudeRecord::Interrupt { at: at(0, 0) }
        );
    }

    #[test]
    fn command_prefix_in_a_later_text_block_is_prompt() {
        assert_eq!(
            parse(
                r#"{"type":"user","timestamp":"2026-11-30T10:00:00.000Z","message":{"role":"user","content":[{"type":"text","text":"hello"},{"type":"text","text":"<command-name>x</command-name>"}]}}"#
            ),
            ClaudeRecord::Prompt { at: at(0, 0) }
        );
    }

    #[test]
    fn tool_result_beside_text_is_tool_result() {
        assert_eq!(
            parse(
                r#"{"type":"user","timestamp":"2026-11-30T10:00:00.000Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t","content":"out"},{"type":"text","text":"note"}]}}"#
            ),
            ClaudeRecord::ToolResult { at: at(0, 0) }
        );
    }

    #[test]
    fn user_without_timestamp_is_ignored_without_time() {
        assert_eq!(
            parse(r#"{"type":"user","message":{"role":"user","content":"hello"}}"#),
            ClaudeRecord::Ignored { at: None }
        );
    }

    #[test]
    fn huge_tool_result_line_is_parsed_fast() {
        let line = format!(
            r#"{{"type":"user","timestamp":"2026-11-30T10:00:00.000Z","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"t","content":"{}"}}]}}}}"#,
            "x".repeat(3_000_000)
        );
        let started = std::time::Instant::now();
        assert_eq!(parse(&line), ClaudeRecord::ToolResult { at: at(0, 0) });
        assert!(
            started.elapsed() < std::time::Duration::from_secs(1),
            "parsing a 3 MB line took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn blank_line_is_ignored_without_time() {
        assert_eq!(
            parse_line("   \t ").unwrap().record,
            ClaudeRecord::Ignored { at: None }
        );
    }

    #[test]
    fn invalid_json_is_an_error() {
        assert!(parse_line("{oops").is_err());
    }

    #[test]
    fn cwd_is_copied_for_every_record_type() {
        let title =
            parse_line(r#"{"type":"custom-title","cwd":"/tmp/a","customTitle":"T"}"#).unwrap();
        assert_eq!(title.cwd.as_deref(), Some("/tmp/a"));
        assert_eq!(title.record, ClaudeRecord::Title("T".to_string()));
        let attachment = parse_line(
            r#"{"type":"attachment","cwd":"/tmp/b","timestamp":"2026-11-30T10:00:00.000Z"}"#,
        )
        .unwrap();
        assert_eq!(attachment.cwd.as_deref(), Some("/tmp/b"));
        assert_eq!(
            attachment.record,
            ClaudeRecord::Ignored { at: Some(at(0, 0)) }
        );
    }

    #[test]
    fn unknown_type_without_timestamp_is_ignored() {
        assert_eq!(
            parse(r#"{"type":"summary"}"#),
            ClaudeRecord::Ignored { at: None }
        );
    }

    #[test]
    fn custom_title_without_title_is_ignored() {
        assert_eq!(
            parse(r#"{"type":"custom-title"}"#),
            ClaudeRecord::Ignored { at: None }
        );
    }
}
