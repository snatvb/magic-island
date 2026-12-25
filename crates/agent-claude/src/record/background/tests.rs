use crate::record::{TaskChanges, parse_line};

fn tasks(line: &str) -> TaskChanges {
    parse_line(line).expect("line parses").tasks
}

fn started(id: &str) -> TaskChanges {
    TaskChanges {
        started: vec![id.to_string()],
        ..Default::default()
    }
}

fn ended(id: &str) -> TaskChanges {
    TaskChanges {
        ended: vec![id.to_string()],
        ..Default::default()
    }
}

fn tool_result(text: &str, is_error: bool) -> String {
    let block = serde_json::json!({
        "type": "tool_result",
        "tool_use_id": "toolu_1",
        "is_error": is_error,
        "content": [{"type": "text", "text": text}],
    });
    serde_json::json!({
        "type": "user",
        "timestamp": "2026-12-12T10:00:00.000Z",
        "message": {"role": "user", "content": [block]},
    })
    .to_string()
}

fn user_text(text: &str) -> String {
    serde_json::json!({
        "type": "user",
        "timestamp": "2026-12-12T10:00:00.000Z",
        "message": {"role": "user", "content": text},
    })
    .to_string()
}

fn queued(operation: &str, text: &str) -> String {
    serde_json::json!({
        "type": "queue-operation",
        "operation": operation,
        "timestamp": "2026-12-12T10:00:00.000Z",
        "content": text,
    })
    .to_string()
}

fn notification(id: &str, body: &str) -> String {
    format!("<task-notification>\n<task-id>{id}</task-id>\n{body}\n</task-notification>")
}

#[test]
fn background_tasks_start_and_end_by_their_task_id() {
    let completed = notification(
        "b1",
        "<tool-use-id>toolu_1</tool-use-id>\n<status>completed</status>",
    );
    let killed = notification("b2", "<status>killed</status>");
    let event = notification(
        "b3",
        "<summary>Monitor event</summary>\n<event>tick</event>",
    );
    let expired = notification(
        "b4",
        "<event>[Monitor expired after 5m with no events delivered.]</event>",
    );
    let cases = [
        (
            tool_result(
                "Command running in background with ID: b1. Output is being written to: /tmp/b1.output",
                false,
            ),
            started("b1"),
        ),
        (
            tool_result(
                "Monitor started (task b2, expires in 30m unless the source ends first)",
                false,
            ),
            started("b2"),
        ),
        (
            tool_result(
                "Async agent launched successfully. (the agentId below is internal)\nagentId: a7f (internal ID)",
                false,
            ),
            started("a7f"),
        ),
        (
            tool_result("Report done.\nagentId: a7f (for resuming)", false),
            TaskChanges::default(),
        ),
        (
            tool_result("Command running in background with ID: b1.", true),
            TaskChanges::default(),
        ),
        (
            tool_result(
                r#"{"message":"Successfully stopped task: b5 (cargo build)","task_id":"b5"}"#,
                false,
            ),
            ended("b5"),
        ),
        (
            tool_result(
                "<tool_use_error>No task found with ID: b6</tool_use_error>",
                true,
            ),
            ended("b6"),
        ),
        (user_text(&completed), ended("b1")),
        (user_text(&killed), ended("b2")),
        (user_text(&event), TaskChanges::default()),
        (user_text(&expired), ended("b4")),
        (queued("enqueue", &completed), ended("b1")),
        (queued("remove", &completed), TaskChanges::default()),
        (
            user_text("<task-id>b1</task-id><status>completed</status>"),
            TaskChanges::default(),
        ),
    ];
    for (line, expected) in cases {
        assert_eq!(tasks(&line), expected, "{line}");
    }
}

#[test]
fn a_task_result_is_recognised_however_its_text_is_written() {
    let cases = [
        (
            r#""\u0043ommand running in background with ID: b2.""#,
            started("b2"),
        ),
        (
            r#""Command running\u0020in background with ID: b3.""#,
            started("b3"),
        ),
        (
            r#""\u007b\u0022message\":\"Successfully stopped task: b4 (x)\"}""#,
            ended("b4"),
        ),
        (
            r#"[{"text":"\u003ctool_use_error>No task found with ID: b5<"}]"#,
            ended("b5"),
        ),
        (
            r#"[{},{"text":"Monitor started (task b6, x)"}]"#,
            TaskChanges::default(),
        ),
        (
            r#"["Monitor started (task b7, x)"]"#,
            TaskChanges::default(),
        ),
        (
            r#"{"text":"Monitor started (task b8, x)"}"#,
            TaskChanges::default(),
        ),
        (r#""Command""#, TaskChanges::default()),
    ];
    for (content, expected) in cases {
        let block = format!(r#"{{"type":"tool_result","content":{content}}}"#);
        let line = format!(r#"{{"type":"user","message":{{"content":[{block}]}}}}"#);
        assert_eq!(tasks(&line), expected, "{content}");
    }
}
