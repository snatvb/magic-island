use super::*;

#[test]
fn same_message_id_with_another_request_id_is_a_new_message() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    apply_main(
        &mut session,
        &mut log,
        [
            assistant(
                at(10, 0, 0),
                "msg_1",
                Some("req_1"),
                OPUS,
                None,
                usage(1, 0),
            ),
            assistant(
                at(10, 0, 1),
                "msg_1",
                Some("req_2"),
                OPUS,
                None,
                usage(1, 0),
            ),
        ],
    );
    assert_eq!(session.message_count(), 2);
}

#[test]
fn window_hit_moves_the_key_to_the_front() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    let mut records: Vec<ClaudeRecord> = vec![plain(at(10, 0, 0), "msg_1")];
    records.extend((2..=16).map(|number| plain(at(10, 0, 0), &format!("msg_{number}"))));
    records.push(plain(at(10, 1, 0), "msg_1"));
    records.push(plain(at(10, 1, 1), "msg_17"));
    records.push(plain(at(10, 1, 2), "msg_1"));
    apply_main(&mut session, &mut log, records);
    assert_eq!(session.message_count(), 17);
}

#[test]
fn key_evicted_from_window_counts_as_new_message() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    let mut records: Vec<ClaudeRecord> = vec![plain(at(10, 0, 0), "msg_1")];
    records.extend((2..=17).map(|number| plain(at(10, 0, 0), &format!("msg_{number}"))));
    records.push(plain(at(10, 1, 0), "msg_1"));
    apply_main(&mut session, &mut log, records);
    assert_eq!(session.message_count(), 18);
}

#[test]
fn key_still_in_window_merges() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    let mut records: Vec<ClaudeRecord> = vec![plain(at(10, 0, 0), "msg_1")];
    records.extend((2..=16).map(|number| plain(at(10, 0, 0), &format!("msg_{number}"))));
    records.push(plain(at(10, 1, 0), "msg_1"));
    apply_main(&mut session, &mut log, records);
    assert_eq!(session.message_count(), 16);
}

#[test]
fn same_key_in_two_streams_counts_twice() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    apply_main(&mut session, &mut log, [plain(at(10, 0, 0), "msg_1")]);
    apply_subagent(&mut session, &mut log, "a", [plain(at(10, 0, 0), "msg_1")]);
    assert_eq!(session.message_count(), 2);
}
