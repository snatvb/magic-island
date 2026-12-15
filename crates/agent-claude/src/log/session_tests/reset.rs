use super::*;

#[test]
fn reset_one_subagent_keeps_the_other() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    apply_subagent(&mut session, &mut log, "a", [plain(at(10, 0, 0), "msg_1")]);
    apply_subagent(&mut session, &mut log, "b", [plain(at(10, 0, 0), "msg_1")]);
    assert_eq!(session.message_count(), 2);
    session.apply_event(log.reset(&Lane::Subagent("a".to_string())));
    assert_eq!(session.message_count(), 1);
}

#[test]
fn reset_main_keeps_subagent_messages() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    apply_main(
        &mut session,
        &mut log,
        [
            ClaudeRecord::Title("A".to_string()),
            plain(at(10, 0, 0), "msg_1"),
        ],
    );
    apply_subagent(&mut session, &mut log, "a", [plain(at(10, 0, 0), "msg_2")]);
    session.apply_event(log.reset(&Lane::Main));
    assert_eq!(session.message_count(), 1);
    assert_eq!(session.name(), "abcdef01");
    assert_eq!(session.model(), None);
    assert_eq!(session.turn().last_activity(), None);
}

#[test]
fn reset_subagent_keeps_main_messages() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    apply_main(&mut session, &mut log, [plain(at(10, 0, 0), "msg_1")]);
    apply_subagent(
        &mut session,
        &mut log,
        "a",
        [plain(at(10, 0, 0), "msg_2"), plain(at(10, 0, 1), "msg_3")],
    );
    session.apply_event(log.reset(&Lane::Subagent("a".to_string())));
    assert_eq!(session.message_count(), 1);
}
