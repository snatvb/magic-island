use super::*;
use crate::claude::SYNTHETIC_MODEL;
use crate::claude::SessionLog;
use crate::claude::record::{AssistantMessage, ClaudeLine, ClaudeRecord};
use crate::session::script::reported_events;
use crate::turn::TurnEvent;
use chrono::TimeDelta;

const ID: &str = "abcdef0123456789";
const OPUS: &str = "claude-opus-5-5";

fn at(hour: u32, minute: u32, second: u32) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(&format!(
        "2026-11-30T{hour:02}:{minute:02}:{second:02}.000Z"
    ))
    .expect("valid timestamp")
    .with_timezone(&Utc)
}

fn new_session() -> Session {
    Session::new(Provider::Claude, ID.to_string())
}

fn line(record: ClaudeRecord) -> ClaudeLine {
    ClaudeLine { cwd: None, record }
}

fn apply_main(
    session: &mut Session,
    log: &mut SessionLog,
    records: impl IntoIterator<Item = ClaudeRecord>,
) {
    for record in records {
        session.apply_events(log.events(&Lane::Main, line(record)));
    }
}

fn apply_subagent(
    session: &mut Session,
    log: &mut SessionLog,
    name: &str,
    records: impl IntoIterator<Item = ClaudeRecord>,
) {
    let lane = Lane::Subagent(name.to_string());
    for record in records {
        session.apply_events(log.events(&lane, line(record)));
    }
}

fn usage(input: u64, output: u64) -> TokenUsage {
    TokenUsage {
        input,
        output,
        cache_read: 0,
        cache_write_5m: 0,
        cache_write_1h: 0,
    }
}

fn assistant(
    at: DateTime<Utc>,
    message_id: &str,
    request_id: Option<&str>,
    model: &str,
    stop_reason: Option<&str>,
    tokens: TokenUsage,
) -> ClaudeRecord {
    ClaudeRecord::Assistant(AssistantMessage {
        at,
        message_id: message_id.to_string(),
        request_id: request_id.map(str::to_string),
        model: model.to_string(),
        stop_reason: stop_reason.map(str::to_string),
        usage: tokens,
        speed: Speed::Standard,
    })
}

fn plain(at: DateTime<Utc>, message_id: &str) -> ClaudeRecord {
    assistant(at, message_id, Some("req_1"), OPUS, None, usage(0, 0))
}

fn table() -> PriceTable {
    PriceTable::from_json(
        r#"{"models":{"test-model":{"input":1.0,"output":1.0,"cache_read":0.0,"cache_write_5m":0.0,"cache_write_1h":0.0}},"families":{}}"#,
    )
    .expect("valid price table")
}

fn within(cost: f64, expected: f64) -> bool {
    (cost - expected).abs() < 1e-9
}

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
fn name_keeps_the_first_cwd() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    for cwd in ["J:\\a", "J:\\b"] {
        let mut with_cwd = line(ClaudeRecord::Ignored { at: None });
        with_cwd.cwd = Some(cwd.to_string());
        session.apply_events(log.events(&Lane::Main, with_cwd));
    }
    assert_eq!(session.name(), "a");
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
fn a_side_turn_without_a_stream_counts_as_the_sessions_own_turn() {
    let mut session = new_session();
    session.apply_event(SessionEvent::Turn {
        lane: Lane::Child("t3-member".to_string()),
        event: TurnEvent::Open(at(10, 0, 0)),
    });
    assert_eq!(
        session.own_running_since(at(10, 0, 5)),
        Some(at(10, 0, 0)),
        "a thread member without its own stream did not keep the session running"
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
fn last_title_wins() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    apply_main(
        &mut session,
        &mut log,
        [
            ClaudeRecord::Title("A".to_string()),
            ClaudeRecord::Title("B".to_string()),
        ],
    );
    assert_eq!(session.name(), "B");
}

#[test]
fn name_comes_from_last_cwd_component() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    let mut with_cwd = line(ClaudeRecord::Ignored { at: None });
    with_cwd.cwd = Some("J:\\proj\\demo\\".to_string());
    session.apply_events(log.events(&Lane::Main, with_cwd));
    assert_eq!(session.name(), "demo");
}

#[test]
fn name_falls_back_to_id_prefix() {
    assert_eq!(new_session().name(), "abcdef01");
}

#[test]
fn synthetic_message_keeps_model_but_shows_in_models_seen() {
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
                usage(0, 0),
            ),
            assistant(
                at(10, 0, 1),
                "msg_2",
                Some("req_1"),
                "<synthetic>",
                None,
                usage(0, 0),
            ),
        ],
    );
    assert_eq!(session.model(), Some(OPUS));
    assert_eq!(
        session.models_seen(),
        BTreeSet::from([OPUS.to_string(), "<synthetic>".to_string()])
    );
}

#[test]
fn unpriced_model_is_listed_and_costs_nothing() {
    let prices = PriceTable::embedded();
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
                "qwen3.8-flash-next",
                None,
                usage(0, 100),
            ),
            assistant(
                at(10, 0, 1),
                "msg_2",
                Some("req_1"),
                OPUS,
                None,
                usage(1_000, 0),
            ),
        ],
    );
    assert_eq!(
        session.unpriced_models(&prices, at(0, 0, 0)),
        BTreeSet::from(["qwen3.8-flash-next".to_string()])
    );
    assert!(
        within(session.cost_total(&prices), 1_000.0 * 4.0 / 1e6),
        "{:?}",
        session.cost_total(&prices)
    );
}

#[test]
fn cost_between_selects_by_second() {
    let prices = PriceTable::embedded();
    let mut session = new_session();
    let mut log = SessionLog::default();
    apply_main(
        &mut session,
        &mut log,
        [
            assistant(
                at(9, 0, 0),
                "msg_1",
                Some("req_1"),
                OPUS,
                None,
                usage(1_000_000, 0),
            ),
            assistant(
                at(11, 0, 0),
                "msg_2",
                Some("req_1"),
                OPUS,
                None,
                usage(1_000_000, 0),
            ),
        ],
    );
    assert!(
        within(session.cost_total(&prices), 8.0),
        "{:?}",
        session.cost_total(&prices)
    );
    let cost = session.cost_between(&prices, at(10, 0, 0), at(12, 0, 0));
    assert!(within(cost, 4.0), "{cost:?}");
}

#[test]
fn cost_between_includes_from_and_excludes_to() {
    let prices = PriceTable::embedded();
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
                usage(1_000_000, 0),
            ),
            assistant(
                at(11, 0, 0),
                "msg_2",
                Some("req_1"),
                OPUS,
                None,
                usage(1_000_000, 0),
            ),
        ],
    );
    let cost = session.cost_between(&prices, at(10, 0, 0), at(11, 0, 0));
    assert!(within(cost, 4.0), "{cost:?}");
}

#[test]
fn cost_by_model_between_groups_the_window_money_by_model() {
    let prices = PriceTable::embedded();
    let mut session = new_session();
    let mut log = SessionLog::default();
    apply_main(
        &mut session,
        &mut log,
        [
            assistant(
                at(9, 0, 0),
                "msg_1",
                Some("req_1"),
                OPUS,
                None,
                usage(1_000_000, 0),
            ),
            assistant(
                at(10, 30, 0),
                "msg_2",
                Some("req_1"),
                "claude-sonnet-5-5",
                None,
                usage(1_000_000, 0),
            ),
            assistant(
                at(11, 0, 0),
                "msg_3",
                Some("req_1"),
                OPUS,
                None,
                usage(1_000_000, 0),
            ),
        ],
    );
    let by_model = session.cost_by_model_between(&prices, at(10, 0, 0), at(12, 0, 0));
    assert_eq!(by_model.len(), 2, "{by_model:?}");
    assert_eq!(by_model[0].0, OPUS);
    assert!(within(by_model[0].1, 4.0), "{:?}", by_model[0]);
    assert_eq!(by_model[1].0, "claude-sonnet-5-5");
    assert!(within(by_model[1].1, 2.0), "{:?}", by_model[1]);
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

#[test]
fn ignored_without_time_never_touches_turn() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    apply_main(&mut session, &mut log, [ClaudeRecord::Ignored { at: None }]);
    assert_eq!(session.turn().last_activity(), None);
}

fn stamp(text: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(text)
        .expect("valid timestamp")
        .with_timezone(&Utc)
}

fn opencode_answer(
    message_id: &str,
    at: DateTime<Utc>,
    completed: Option<DateTime<Utc>>,
    output: u64,
) -> AnswerRecord {
    AnswerRecord {
        lane: Lane::Main,
        key: message_id.to_string(),
        at,
        model: OPUS.to_string(),
        speed: Speed::Standard,
        usage: usage(0, output),
        reported_cost: None,
        started: Some(at),
        completed,
    }
}

#[test]
fn answer_speed_runs_from_the_record_before_it_to_the_last_merged_line() {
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
                None,
                usage(0, 300),
            ),
            assistant(
                at(10, 0, 15),
                "msg_1",
                Some("req_1"),
                OPUS,
                None,
                usage(0, 450),
            ),
            ClaudeRecord::ToolResult { at: at(10, 0, 16) },
            assistant(
                at(10, 0, 20),
                "msg_2",
                Some("req_1"),
                OPUS,
                None,
                usage(0, 250),
            ),
        ],
    );
    let first = session.answer_speed_between(at(9, 55, 16), at(10, 0, 16));
    assert_eq!(
        first.output_tokens, 450,
        "the merged line's usage is the answer's"
    );
    assert_eq!(
        first.answer_ms, 15_000,
        "from the prompt to the last merged line"
    );
    assert_eq!(first.tokens_per_second(), Some(30.0));
    let both = session.answer_speed_between(at(9, 55, 20), at(10, 0, 20));
    assert_eq!(both.output_tokens, 700);
    assert_eq!(
        both.answer_ms, 19_000,
        "the second answer starts at the tool result"
    );
    assert!(within(
        both.tokens_per_second().unwrap_or_default(),
        700_000.0 / 19_000.0
    ));
    assert_eq!(
        session.overlap_weighted_output_tokens_between(at(9, 59, 16), at(10, 0, 16)),
        450.0
    );
}

#[test]
fn an_answer_without_a_preceding_record_has_no_duration_yet_feeds_the_island() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    apply_main(
        &mut session,
        &mut log,
        [assistant(
            at(10, 0, 0),
            "msg_1",
            Some("req_1"),
            OPUS,
            None,
            usage(0, 250),
        )],
    );
    assert_eq!(
        session
            .answer_speed_between(at(9, 55, 0), at(10, 0, 10))
            .tokens_per_second(),
        None
    );
    assert_eq!(
        session.overlap_weighted_output_tokens_between(at(9, 59, 10), at(10, 0, 10)),
        250.0
    );
}

#[test]
fn an_opencode_answer_starts_at_created_and_counts_only_once_completed() {
    let mut session = Session::new(Provider::OpenCode, ID.to_string());
    session.apply_events(reported_events(
        opencode_answer("m1", at(10, 0, 0), None, 1_000),
        None,
    ));
    assert_eq!(
        session
            .answer_speed_between(at(9, 55, 0), at(10, 0, 10))
            .tokens_per_second(),
        None
    );
    assert_eq!(
        session.overlap_weighted_output_tokens_between(at(9, 59, 0), at(10, 0, 10)),
        0.0,
        "an answer without completed is not an ended one"
    );
    session.apply_events(reported_events(
        opencode_answer("m1", at(10, 0, 0), Some(at(10, 0, 10)), 1_000),
        None,
    ));
    assert!(within(
        session
            .answer_speed_between(at(9, 55, 10), at(10, 0, 10))
            .tokens_per_second()
            .unwrap_or_default(),
        100.0
    ));
    assert_eq!(
        session.overlap_weighted_output_tokens_between(at(9, 59, 10), at(10, 0, 10)),
        1_000.0
    );
}

#[test]
fn the_island_window_counts_an_answer_ending_exactly_sixty_seconds_back() {
    let mut session = Session::new(Provider::OpenCode, ID.to_string());
    let now = at(10, 1, 0);
    session.apply_events(reported_events(
        opencode_answer("edge", at(10, 0, 0), Some(at(10, 0, 0)), 60),
        None,
    ));
    session.apply_events(reported_events(
        opencode_answer(
            "gone",
            at(10, 0, 0),
            Some(stamp("2026-11-30T10:00:00.000Z") - chrono::TimeDelta::milliseconds(1)),
            600,
        ),
        None,
    ));
    assert_eq!(
        session.overlap_weighted_output_tokens_between(now - chrono::TimeDelta::seconds(60), now),
        60.0
    );
}

#[test]
fn the_row_window_closes_at_five_minutes_and_skips_answers_without_a_usable_duration() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    apply_main(
        &mut session,
        &mut log,
        [
            assistant(
                at(9, 58, 0),
                "msg_0",
                Some("req_0"),
                OPUS,
                None,
                usage(0, 700),
            ),
            ClaudeRecord::Prompt { at: at(9, 54, 50) },
            assistant(
                at(9, 54, 55),
                "msg_1",
                Some("req_1"),
                OPUS,
                None,
                usage(0, 500),
            ),
            assistant(
                at(9, 55, 0),
                "msg_1",
                Some("req_1"),
                OPUS,
                None,
                usage(0, 1_000),
            ),
            ClaudeRecord::Prompt {
                at: stamp("2026-11-30T09:59:59.001Z"),
            },
            assistant(
                stamp("2026-11-30T09:59:59.002Z"),
                "msg_2",
                Some("req_2"),
                OPUS,
                None,
                usage(0, 500),
            ),
            assistant(
                stamp("2026-11-30T09:59:59.999Z"),
                "msg_2",
                Some("req_2"),
                OPUS,
                None,
                usage(0, 500),
            ),
        ],
    );
    let speed = session.answer_speed_between(at(9, 54, 59), at(10, 0, 0));
    assert_eq!(
        speed.output_tokens, 1_000,
        "only the ten-second answer counts"
    );
    assert_eq!(speed.answer_ms, 10_000);
    assert!(within(speed.tokens_per_second().unwrap_or_default(), 100.0));
    assert_eq!(
        session.overlap_weighted_output_tokens_between(at(9, 59, 0), at(10, 0, 0)),
        500.0,
        "the sub-second answer has no row speed but feeds the island"
    );
}

#[test]
fn an_error_answer_without_output_tokens_is_neither_row_speed_nor_island_output() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    apply_main(
        &mut session,
        &mut log,
        [
            ClaudeRecord::Prompt { at: at(10, 0, 0) },
            assistant(
                at(10, 2, 0),
                "err",
                None,
                SYNTHETIC_MODEL,
                Some("stop_sequence"),
                usage(0, 0),
            ),
            ClaudeRecord::Prompt { at: at(10, 2, 5) },
            assistant(
                at(10, 2, 15),
                "ok",
                Some("req_ok"),
                OPUS,
                Some("end_turn"),
                usage(0, 1_000),
            ),
        ],
    );
    let speed = session.answer_speed_between(at(9, 57, 20), at(10, 2, 20));
    assert_eq!(speed.output_tokens, 1_000);
    assert_eq!(
        speed.answer_ms, 10_000,
        "a two-minute zero-token error answer is not generation time"
    );
    assert!(within(speed.tokens_per_second().unwrap_or_default(), 100.0));
    assert_eq!(
        session.overlap_weighted_output_tokens_between(at(10, 1, 20), at(10, 2, 20)),
        1_000.0
    );
}

#[test]
fn short_answers_feed_the_island_but_only_long_answers_move_the_row_speed() {
    let mut lines: Vec<ClaudeRecord> = vec![ClaudeRecord::Prompt { at: at(10, 0, 0) }];
    let mut clock = at(10, 0, 0);
    for step in 0..10u32 {
        let long = step == 4 || step == 9;
        let (output, millis) = if long { (1_200, 15_000) } else { (40, 3_400) };
        clock += TimeDelta::milliseconds(millis);
        lines.push(assistant(
            clock,
            &format!("msg_{step}"),
            Some("req_1"),
            OPUS,
            Some("tool_use"),
            usage(0, output),
        ));
        clock += TimeDelta::seconds(2);
        lines.push(ClaudeRecord::ToolResult { at: clock });
    }
    let mut session = new_session();
    let mut log = SessionLog::default();
    apply_main(&mut session, &mut log, lines);
    let speed = session.answer_speed_between(clock - TimeDelta::minutes(5), clock);
    assert_eq!(speed.output_tokens, 2_400);
    assert_eq!(speed.answer_ms, 30_000, "only the two long answers count");
    assert!(within(speed.tokens_per_second().unwrap_or_default(), 80.0));
    assert!(
        within(
            session.overlap_weighted_output_tokens_between(clock - TimeDelta::minutes(1), clock),
            2_560.0 + 40.0 * 2_400.0 / 3_400.0
        ),
        "the island counts the full answers that ended inside its minute and the 2.4 s of \
         the earlier answer that ran into it"
    );
}

#[test]
fn subagent_records_never_move_the_start_of_a_main_stream_answer() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    apply_main(
        &mut session,
        &mut log,
        [
            ClaudeRecord::Prompt { at: at(10, 0, 0) },
            assistant(
                at(10, 0, 5),
                "main1",
                Some("req_1"),
                OPUS,
                Some("tool_use"),
                usage(0, 250),
            ),
        ],
    );
    apply_subagent(
        &mut session,
        &mut log,
        "agent-1",
        [ClaudeRecord::Prompt { at: at(10, 0, 6) }],
    );
    apply_main(
        &mut session,
        &mut log,
        [ClaudeRecord::Prompt { at: at(10, 0, 7) }],
    );
    apply_subagent(
        &mut session,
        &mut log,
        "agent-1",
        [assistant(
            at(10, 0, 26),
            "sub1",
            Some("req_2"),
            OPUS,
            Some("end_turn"),
            usage(0, 2_000),
        )],
    );
    apply_main(
        &mut session,
        &mut log,
        [
            ClaudeRecord::ToolResult { at: at(10, 1, 0) },
            assistant(
                at(10, 1, 10),
                "main2",
                Some("req_3"),
                OPUS,
                Some("end_turn"),
                usage(0, 300),
            ),
        ],
    );
    let speed = session.answer_speed_between(at(9, 56, 20), at(10, 1, 20));
    assert_eq!(speed.output_tokens, 2_550);
    assert_eq!(
        speed.answer_ms, 35_000,
        "5 s + 20 s + 10 s: the subagent records never shift a main answer's start"
    );
}

#[test]
fn the_row_window_counts_answers_overlapping_it_not_only_those_ending_in_it() {
    let started_before_window = {
        let mut session = new_session();
        let mut log = SessionLog::default();
        apply_main(
            &mut session,
            &mut log,
            [
                ClaudeRecord::Prompt { at: at(9, 59, 40) },
                assistant(
                    at(10, 0, 2),
                    "overlap",
                    Some("req_1"),
                    OPUS,
                    Some("end_turn"),
                    usage(0, 500),
                ),
            ],
        );
        session
    };
    let ended_after_window = {
        let mut session = new_session();
        let mut log = SessionLog::default();
        apply_main(
            &mut session,
            &mut log,
            [
                ClaudeRecord::Prompt { at: at(9, 59, 40) },
                assistant(
                    at(10, 0, 10),
                    "late",
                    Some("req_1"),
                    OPUS,
                    Some("end_turn"),
                    usage(0, 500),
                ),
            ],
        );
        session
    };
    let touched_the_start_edge = {
        let mut session = new_session();
        let mut log = SessionLog::default();
        apply_main(
            &mut session,
            &mut log,
            [
                ClaudeRecord::Prompt { at: at(9, 59, 35) },
                assistant(
                    at(10, 0, 0),
                    "edge",
                    Some("req_1"),
                    OPUS,
                    Some("end_turn"),
                    usage(0, 500),
                ),
            ],
        );
        session
    };
    assert!(
        within(
            started_before_window
                .answer_speed_between(at(10, 0, 0), at(10, 0, 5))
                .tokens_per_second()
                .unwrap_or_default(),
            500_000.0 / 22_000.0
        ),
        "an answer started 20 s ago and ended 3 s ago still gives a session speed"
    );
    assert!(
        within(
            ended_after_window
                .answer_speed_between(at(10, 0, 0), at(10, 0, 5))
                .tokens_per_second()
                .unwrap_or_default(),
            500_000.0 / 30_000.0
        ),
        "an answer whose span reaches into the window counts even if it ended after it"
    );
    assert_eq!(
        touched_the_start_edge
            .answer_speed_between(at(10, 0, 0), at(10, 0, 5))
            .tokens_per_second(),
        None,
        "an answer ending exactly at the window start has no share inside it"
    );
}

#[test]
fn stored_message_stays_small() {
    assert!(
        std::mem::size_of::<StoredMessage>() <= 72,
        "{}",
        std::mem::size_of::<StoredMessage>()
    );
}

#[test]
fn provider_and_id_are_reported() {
    let session = new_session();
    assert_eq!(session.provider(), Provider::Claude);
    assert_eq!(session.id(), ID);
}

#[test]
fn claude_stored_messages_have_no_reported_cost() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    apply_main(&mut session, &mut log, [plain(at(10, 0, 0), "msg_1")]);
    assert!(
        session
            .stored_messages()
            .all(|message| message.reported_cost().is_none())
    );
}
