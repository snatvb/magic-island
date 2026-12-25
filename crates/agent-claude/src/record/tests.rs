use super::*;

const FIXTURE: &str = include_str!("../../tests/fixtures/records.jsonl");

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
        parse(r#"{"type":"assistant","timestamp":"not a date","message":{"id":"m","model":"x"}}"#),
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
    let title = parse_line(r#"{"type":"custom-title","cwd":"/tmp/a","customTitle":"T"}"#).unwrap();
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

#[test]
fn every_shape_of_user_content_is_read() {
    let prompt = ClaudeRecord::Prompt { at: at(0, 0) };
    let interrupt = ClaudeRecord::Interrupt { at: at(0, 0) };
    let tool_result = ClaudeRecord::ToolResult { at: at(0, 0) };
    let command = ClaudeRecord::Ignored { at: Some(at(0, 0)) };
    let interrupt_block = r#"{"type":"text","text":"[Request interrupted by user]"}"#;
    let cases = [
        (r#""hello""#, &prompt),
        (r#""\u005bRequest interrupted by user]""#, &interrupt),
        (r#""<command\u002dname>x""#, &command),
        (r#""\ud800 is half a pair""#, &prompt),
        (r#"{"type":"tool_result"}"#, &prompt),
        ("null", &prompt),
        (r#"[{"type":"image","source":{"data":"x"}}]"#, &prompt),
        (
            r#"[{"type":"thinking","text":"[Request interrupted by user]"}]"#,
            &prompt,
        ),
        (
            &format!(r#"[{{"type":"text","text":7}},{interrupt_block}]"#),
            &interrupt,
        ),
        (
            &format!(r#"[{{"type":"text","text":"\ud800"}},{interrupt_block}]"#),
            &interrupt,
        ),
        (r#"["note",7,null,{"type":"tool_result"}]"#, &tool_result),
        (r#"[{"type":["tool_result"]}]"#, &prompt),
        (r#"[{"t\u0079pe":"tool\u005fresult"}]"#, &tool_result),
        (r#"[{"type":"text","type":"tool_result"}]"#, &tool_result),
        (r#"[{"type":"tool_result","type":"text"}]"#, &prompt),
    ];
    let line = |message: &str| {
        format!(r#"{{"type":"user","timestamp":"2026-11-30T10:00:00.000Z","message":{message}}}"#)
    };
    assert_eq!(parse(&line("{}")), prompt, "no content");
    for (content, expected) in cases {
        let written = line(&format!(r#"{{"content":{content}}}"#));
        assert_eq!(&parse(&written), expected, "{content}");
    }
}

#[test]
fn escaped_fields_are_unescaped() {
    let line = r#"{"type":"assistant","timestamp":"2026-11-30T10:00:00.000Z","cwd":"J:\\proj\\\u0434","requestId":"r\u0031","message":{"id":"m\u0031","model":"claude\u002dopus","stop_reason":"end\u005fturn","usage":{"speed":"f\u0061st"}}}"#;
    let parsed = parse_line(line).expect("line parses");
    assert_eq!(parsed.cwd.as_deref(), Some("J:\\proj\\д"));
    let ClaudeRecord::Assistant(message) = parsed.record else {
        panic!("expected assistant, got {:?}", parsed.record);
    };
    assert_eq!(message.message_id, "m1");
    assert_eq!(message.model, "claude-opus");
    assert_eq!(message.stop_reason.as_deref(), Some("end_turn"));
    assert_eq!(message.request_id.as_deref(), Some("r1"));
    assert_eq!(message.speed, Speed::Fast);
    assert_eq!(
        parse(r#"{"type":"custom-title","customTitle":"A \"quoted\" title\n\u0434"}"#),
        ClaudeRecord::Title("A \"quoted\" title\nд".to_string())
    );
}
