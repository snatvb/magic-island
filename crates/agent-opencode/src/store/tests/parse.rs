use super::*;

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
fn only_an_aborted_error_marks_the_answer_aborted() {
    let cases = [
        (
            r#""error":{"type":"aborted","message":"Step interrupted"}"#,
            true,
        ),
        (r#""error":{"type":"provider.invalid-output"}"#, false),
        (r#""finish":"stop""#, false),
    ];
    for (tail, expected) in cases {
        let json = format!(r#"{{"time":{{"created":1764670000000}},"model":{{"id":"m"}},{tail}}}"#);
        let parsed = parse_answer("s1", "m1", &json).expect("valid answer");
        assert_eq!(parsed.aborted, expected, "{json}");
    }
}
