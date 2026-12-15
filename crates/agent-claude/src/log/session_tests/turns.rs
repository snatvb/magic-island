use super::*;

#[test]
fn every_final_stop_reason_closes_the_turn() {
    for reason in ["end_turn", "stop_sequence", "max_tokens", "refusal"] {
        let mut session = new_session();
        let mut log = SessionLog::default();
        apply_main(
            &mut session,
            &mut log,
            [
                ClaudeRecord::Prompt { at: at(10, 0, 0) },
                assistant(at(10, 0, 1), "msg_1", None, OPUS, Some(reason), usage(0, 0)),
            ],
        );
        assert_eq!(session.turn().running_since(at(10, 0, 2)), None, "{reason}");
    }
}

#[test]
fn tool_use_and_tool_result_turn_closes_on_end_turn() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    apply_main(
        &mut session,
        &mut log,
        [
            ClaudeRecord::Prompt { at: at(10, 0, 0) },
            assistant(
                at(10, 0, 5),
                "msg_1",
                Some("req_1"),
                OPUS,
                Some("tool_use"),
                usage(0, 0),
            ),
            ClaudeRecord::ToolResult { at: at(10, 0, 6) },
            assistant(
                at(10, 0, 9),
                "msg_2",
                Some("req_1"),
                OPUS,
                Some("end_turn"),
                usage(0, 0),
            ),
        ],
    );
    assert_eq!(session.message_count(), 2);
    assert_eq!(session.turn().running_since(at(10, 0, 10)), None);
}

#[test]
fn turn_stays_open_without_closing_assistant() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    apply_main(
        &mut session,
        &mut log,
        [
            ClaudeRecord::Prompt { at: at(10, 0, 0) },
            assistant(
                at(10, 0, 5),
                "msg_1",
                Some("req_1"),
                OPUS,
                Some("tool_use"),
                usage(0, 0),
            ),
            ClaudeRecord::ToolResult { at: at(10, 0, 6) },
        ],
    );
    assert_eq!(
        session.turn().running_since(at(10, 0, 10)),
        Some(at(10, 0, 0))
    );
}

#[test]
fn claude_main_turn_still_idles_out_after_ten_minutes() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    apply_main(
        &mut session,
        &mut log,
        [ClaudeRecord::Prompt { at: at(10, 0, 0) }],
    );
    assert_eq!(session.running_since(at(10, 9, 59)), Some(at(10, 0, 0)));
    assert_eq!(session.running_since(at(10, 10, 0)), None);
}

#[test]
fn ignored_without_time_never_touches_turn() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    apply_main(&mut session, &mut log, [ClaudeRecord::Ignored { at: None }]);
    assert_eq!(session.turn().last_activity(), None);
}
