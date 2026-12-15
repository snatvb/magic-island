use super::*;
use magic_island_pricing::PriceTable;

fn table() -> PriceTable {
    PriceTable::from_json(
        r#"{"models":{"test-model":{"input":1.0,"output":1.0,"cache_read":0.0,"cache_write_5m":0.0,"cache_write_1h":0.0}},"families":{}}"#,
    )
    .expect("valid price table")
}

#[test]
fn repeated_streaming_record_merges_usage() {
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
                "test-model",
                None,
                usage(0, 5),
            ),
            assistant(
                at(10, 0, 1),
                "msg_1",
                Some("req_1"),
                "test-model",
                None,
                usage(0, 9),
            ),
        ],
    );
    assert_eq!(session.message_count(), 1);
    assert!(
        within(session.cost_total(&table()), 9.0e-6),
        "{:?}",
        session.cost_total(&table())
    );
}

#[test]
fn late_duplicate_of_closed_message_does_not_reopen_turn() {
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
                Some("end_turn"),
                usage(0, 0),
            ),
            assistant(
                at(10, 0, 6),
                "msg_1",
                Some("req_1"),
                OPUS,
                None,
                usage(0, 0),
            ),
        ],
    );
    assert_eq!(session.turn().running_since(at(10, 0, 7)), None);
    assert_eq!(session.message_count(), 1);
}

#[test]
fn streaming_duplicates_close_on_the_final_record() {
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
                None,
                usage(0, 0),
            ),
            assistant(
                at(10, 0, 2),
                "msg_1",
                Some("req_1"),
                OPUS,
                Some("tool_use"),
                usage(0, 0),
            ),
            assistant(
                at(10, 0, 3),
                "msg_1",
                Some("req_1"),
                OPUS,
                Some("end_turn"),
                usage(0, 0),
            ),
        ],
    );
    assert_eq!(session.turn().running_since(at(10, 0, 4)), None);
    assert_eq!(session.message_count(), 1);
}

#[test]
fn merge_keeps_the_maximum_usage() {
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
                "test-model",
                None,
                usage(0, 9),
            ),
            assistant(
                at(10, 0, 1),
                "msg_1",
                Some("req_1"),
                "test-model",
                None,
                usage(0, 5),
            ),
        ],
    );
    assert_eq!(session.message_count(), 1);
    assert!(
        within(session.cost_total(&table()), 9.0e-6),
        "{:?}",
        session.cost_total(&table())
    );
}
