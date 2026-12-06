use chrono::{DateTime, Utc};

use super::*;

const AT: &str = "2026-12-01T16:50:39.546Z";

fn utc(text: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(text)
        .unwrap()
        .with_timezone(&Utc)
}

fn line(kind: &str, payload: &str) -> String {
    format!(r#"{{"type":"{kind}","timestamp":"{AT}","payload":{payload}}}"#)
}

fn meta(id: &str, cwd: &str, parent: Option<&str>, agent_name: Option<&str>) -> CodexRecord {
    CodexRecord::Meta(CodexMeta {
        id: id.to_string(),
        cwd: Some(cwd.to_string()),
        parent: parent.map(str::to_string),
        agent_name: agent_name.map(str::to_string),
    })
}

fn usage(input: u64, cache_read: u64, cache_write_5m: u64, output: u64) -> TokenUsage {
    TokenUsage {
        input,
        output,
        cache_read,
        cache_write_5m,
        cache_write_1h: 0,
    }
}

#[test]
fn parse_line_maps_each_record_kind() {
    let at = utc(AT);
    let cases = vec![
        (
            line(
                "session_meta",
                r#"{"id":"main","cwd":"/work","source":"vscode"}"#,
            ),
            meta("main", "/work", None, None),
        ),
        (
            line(
                "session_meta",
                r#"{"id":"sub1","cwd":"/work","parent_thread_id":"main","agent_nickname":"Ada","source":{"subagent":{"thread_spawn":{"parent_thread_id":"other","agent_path":"/root/ignored"}}}}"#,
            ),
            meta("sub1", "/work", Some("main"), Some("Ada")),
        ),
        (
            line(
                "session_meta",
                r#"{"id":"sub2","cwd":"/work","source":{"subagent":{"thread_spawn":{"parent_thread_id":"main","agent_path":"/root/contact_tests"}}}}"#,
            ),
            meta("sub2", "/work", Some("main"), Some("contact_tests")),
        ),
        (
            line(
                "session_meta",
                r#"{"id":"guard","cwd":"/work","parent_thread_id":"main","source":{"subagent":{"other":"guardian"}}}"#,
            ),
            meta("guard", "/work", Some("main"), Some("guardian")),
        ),
        (
            line(
                "turn_context",
                r#"{"model":"gpt-test","service_tier":null}"#,
            ),
            CodexRecord::TurnContext {
                at,
                model: "gpt-test".to_string(),
                speed: Speed::Standard,
            },
        ),
        (
            line(
                "turn_context",
                r#"{"model":"gpt-test","service_tier":"priority"}"#,
            ),
            CodexRecord::TurnContext {
                at,
                model: "gpt-test".to_string(),
                speed: Speed::Fast,
            },
        ),
        (
            line("event_msg", r#"{"type":"task_started"}"#),
            CodexRecord::TaskStarted { at },
        ),
        (
            line("event_msg", r#"{"type":"task_complete"}"#),
            CodexRecord::TaskEnded { at },
        ),
        (
            line("event_msg", r#"{"type":"turn_aborted"}"#),
            CodexRecord::TaskEnded { at },
        ),
        (
            line(
                "response_item",
                r#"{"type":"message","role":"user","content":[{"type":"input_text","text":"hi"}]}"#,
            ),
            CodexRecord::Input { at },
        ),
        (
            line(
                "response_item",
                r#"{"type":"message","role":"developer","content":[]}"#,
            ),
            CodexRecord::Ignored,
        ),
        (
            line(
                "response_item",
                r#"{"type":"function_call_output","call_id":"c"}"#,
            ),
            CodexRecord::Input { at },
        ),
        (
            line(
                "response_item",
                r#"{"type":"custom_tool_call_output","call_id":"c"}"#,
            ),
            CodexRecord::Input { at },
        ),
        (
            line("response_item", r#"{"type":"reasoning","summary":[]}"#),
            CodexRecord::Ignored,
        ),
        (
            line(
                "token_usage_record",
                r#"{"response_id":"resp_1","usage":{"input_tokens":32075,"cached_input_tokens":29568,"cache_write_input_tokens":0,"output_tokens":92,"reasoning_output_tokens":40}}"#,
            ),
            CodexRecord::Usage {
                at,
                response_id: "resp_1".to_string(),
                usage: usage(2507, 29568, 0, 92),
            },
        ),
        (
            line(
                "token_usage_record",
                r#"{"response_id":"resp_2","usage":{"input_tokens":1000,"cached_input_tokens":200,"cache_write_input_tokens":100,"output_tokens":5}}"#,
            ),
            CodexRecord::Usage {
                at,
                response_id: "resp_2".to_string(),
                usage: usage(700, 200, 100, 5),
            },
        ),
        (
            line(
                "token_usage_record",
                r#"{"response_id":"resp_3","usage":{"input_tokens":10,"output_tokens":3}}"#,
            ),
            CodexRecord::Usage {
                at,
                response_id: "resp_3".to_string(),
                usage: usage(10, 0, 0, 3),
            },
        ),
        (
            line("event_msg", r#"{"type":"token_count","info":null}"#),
            CodexRecord::Ignored,
        ),
        (
            format!(r#"{{"timestamp":"{AT}","payload":{{"type":"task_started"}}}}"#),
            CodexRecord::Ignored,
        ),
        (line("world_state", r#"{"files":[]}"#), CodexRecord::Ignored),
        ("42".to_string(), CodexRecord::Ignored),
    ];
    for (input, expected) in cases {
        assert_eq!(parse_line(&input).unwrap(), expected, "{input}");
    }
}

#[test]
fn parse_line_rejects_broken_lines() {
    let cases = [
        "{oops".to_string(),
        line("token_usage_record", r#"{"usage":{"input_tokens":1}}"#),
        line("turn_context", r#"{"service_tier":null}"#),
    ];
    for input in cases {
        assert!(parse_line(&input).is_err(), "{input}");
    }
}
