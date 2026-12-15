use super::*;

#[test]
fn subagent_closing_message_does_not_close_main_turn() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    apply_main(
        &mut session,
        &mut log,
        [ClaudeRecord::Prompt { at: at(10, 0, 0) }],
    );
    apply_subagent(
        &mut session,
        &mut log,
        "a",
        [assistant(
            at(10, 0, 30),
            "msg_1",
            Some("req_1"),
            OPUS,
            Some("end_turn"),
            usage(0, 1),
        )],
    );
    assert_eq!(
        session.turn().running_since(at(10, 0, 40)),
        Some(at(10, 0, 0))
    );
    assert_eq!(session.last_activity(), Some(at(10, 0, 30)));
}

#[test]
fn subagent_prompt_does_not_open_main_turn() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    apply_subagent(
        &mut session,
        &mut log,
        "a",
        [ClaudeRecord::Prompt { at: at(10, 5, 0) }],
    );
    assert_eq!(session.turn().running_since(at(10, 6, 0)), None);
}

#[test]
fn a_side_turn_of_a_registered_subagent_is_not_the_sessions_own_turn() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    apply_subagent(
        &mut session,
        &mut log,
        "agent-1",
        [ClaudeRecord::Prompt { at: at(10, 0, 0) }],
    );
    assert_eq!(
        session.running_since(at(10, 0, 5)),
        Some(at(10, 0, 0)),
        "the session stopped looking running while its subagent's turn was open"
    );
    assert_eq!(
        session.own_running_since(at(10, 0, 5)),
        None,
        "the subagent's own side turn counted as the session's own running turn"
    );
}

#[test]
fn subagent_run_keeps_session_running_after_main_turn_closed() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    apply_main(
        &mut session,
        &mut log,
        [
            ClaudeRecord::Prompt { at: at(10, 0, 0) },
            assistant(
                at(10, 0, 0),
                "msg_1",
                Some("req_1"),
                OPUS,
                Some("end_turn"),
                usage(0, 0),
            ),
        ],
    );
    apply_subagent(
        &mut session,
        &mut log,
        "a",
        [
            ClaudeRecord::Prompt { at: at(10, 1, 0) },
            plain(at(10, 2, 0), "msg_2"),
        ],
    );
    assert_eq!(session.running_since(at(10, 3, 0)), Some(at(10, 1, 0)));
}

#[test]
fn subagent_closing_message_stops_the_session() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    apply_main(
        &mut session,
        &mut log,
        [
            ClaudeRecord::Prompt { at: at(10, 0, 0) },
            assistant(
                at(10, 0, 0),
                "msg_1",
                Some("req_1"),
                OPUS,
                Some("end_turn"),
                usage(0, 0),
            ),
        ],
    );
    apply_subagent(
        &mut session,
        &mut log,
        "a",
        [
            ClaudeRecord::Prompt { at: at(10, 1, 0) },
            plain(at(10, 2, 0), "msg_2"),
        ],
    );
    assert_eq!(session.running_since(at(10, 3, 0)), Some(at(10, 1, 0)));
    apply_subagent(
        &mut session,
        &mut log,
        "a",
        [assistant(
            at(10, 4, 0),
            "msg_3",
            Some("req_1"),
            OPUS,
            Some("end_turn"),
            usage(0, 0),
        )],
    );
    assert_eq!(session.running_since(at(10, 5, 0)), None);
    assert_eq!(session.last_activity(), Some(at(10, 4, 0)));
}

#[test]
fn main_turn_start_wins_and_the_side_turn_takes_over_after_it() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    apply_main(
        &mut session,
        &mut log,
        [ClaudeRecord::Prompt { at: at(9, 59, 0) }],
    );
    apply_subagent(
        &mut session,
        &mut log,
        "a",
        [ClaudeRecord::Prompt { at: at(10, 1, 0) }],
    );
    assert_eq!(session.running_since(at(10, 1, 30)), Some(at(9, 59, 0)));
    apply_main(
        &mut session,
        &mut log,
        [assistant(
            at(10, 2, 0),
            "msg_1",
            Some("req_1"),
            OPUS,
            Some("end_turn"),
            usage(0, 0),
        )],
    );
    assert_eq!(session.running_since(at(10, 3, 0)), Some(at(10, 1, 0)));
}

#[test]
fn subagent_silent_for_ten_minutes_is_not_running() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    apply_subagent(
        &mut session,
        &mut log,
        "a",
        [ClaudeRecord::Prompt { at: at(10, 1, 0) }],
    );
    assert_eq!(session.running_since(at(10, 5, 0)), Some(at(10, 1, 0)));
    assert_eq!(session.running_since(at(10, 11, 0)), None);
}

#[test]
fn subagent_records_keep_an_open_main_turn_alive_but_never_reopen_a_closed_one() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    apply_main(
        &mut session,
        &mut log,
        [
            ClaudeRecord::Prompt { at: at(10, 0, 0) },
            assistant(
                at(10, 0, 1),
                "msg_1",
                Some("req_1"),
                OPUS,
                Some("end_turn"),
                usage(0, 0),
            ),
        ],
    );
    apply_subagent(
        &mut session,
        &mut log,
        "a",
        [
            ClaudeRecord::Prompt { at: at(10, 1, 0) },
            ClaudeRecord::ToolResult { at: at(10, 1, 30) },
            ClaudeRecord::Ignored {
                at: Some(at(10, 2, 0)),
            },
            plain(at(10, 2, 30), "msg_2"),
        ],
    );
    assert_eq!(session.turn().last_activity(), Some(at(10, 2, 30)));
    assert_eq!(session.turn().running_since(at(10, 3, 0)), None);
    assert_eq!(session.last_activity(), Some(at(10, 2, 30)));
}

#[test]
fn a_foreground_subagent_keeps_the_waiting_main_turn_running_past_ten_minutes() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    apply_main(
        &mut session,
        &mut log,
        [ClaudeRecord::Prompt { at: at(10, 0, 0) }],
    );
    apply_subagent(
        &mut session,
        &mut log,
        "a",
        [
            ClaudeRecord::Prompt { at: at(10, 1, 0) },
            plain(at(10, 8, 0), "msg_2"),
            plain(at(10, 16, 0), "msg_3"),
        ],
    );
    assert_eq!(
        session.turn().running_since(at(10, 20, 0)),
        Some(at(10, 0, 0))
    );
    assert_eq!(session.running_since(at(10, 20, 0)), Some(at(10, 0, 0)));
}
