use super::*;
use chrono::{DateTime, TimeDelta, Utc};

fn stamp(text: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(text)
        .expect("valid timestamp")
        .with_timezone(&Utc)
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
fn claude_stored_messages_have_no_reported_cost() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    apply_main(&mut session, &mut log, [plain(at(10, 0, 0), "msg_1")]);
    assert!(
        session
            .answers_between(DateTime::<Utc>::MIN_UTC, DateTime::<Utc>::MAX_UTC)
            .all(|answer| answer.reported.is_none())
    );
}
