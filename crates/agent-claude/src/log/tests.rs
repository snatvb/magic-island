use chrono::{DateTime, TimeZone, Utc};

use super::*;
use crate::record::{AssistantMessage, ClaudeRecord};
use magic_island_core::pricing::{Speed, TokenUsage};
use magic_island_core::session::AnswerRecord;

enum Step {
    Line(Lane, Option<&'static str>, ClaudeRecord),
    Reset(Lane),
}

fn at(minute: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 1, 10, minute, 0).unwrap()
}

fn prompt(lane: Lane, cwd: Option<&'static str>, minute: u32) -> Step {
    Step::Line(lane, cwd, ClaudeRecord::Prompt { at: at(minute) })
}

fn assistant(
    minute: u32,
    message_id: &str,
    model: &str,
    stop_reason: Option<&str>,
    output: u64,
) -> Step {
    Step::Line(
        Lane::Main,
        None,
        ClaudeRecord::Assistant(AssistantMessage {
            at: at(minute),
            message_id: message_id.to_string(),
            request_id: Some("req_1".to_string()),
            model: model.to_string(),
            stop_reason: stop_reason.map(str::to_string),
            usage: TokenUsage {
                output,
                ..Default::default()
            },
            speed: Speed::Standard,
        }),
    )
}

fn assistant_with_request(
    minute: u32,
    message_id: &str,
    request_id: Option<&str>,
    output: u64,
) -> Step {
    Step::Line(
        Lane::Main,
        None,
        ClaudeRecord::Assistant(AssistantMessage {
            at: at(minute),
            message_id: message_id.to_string(),
            request_id: request_id.map(str::to_string),
            model: "m".to_string(),
            stop_reason: None,
            usage: TokenUsage {
                output,
                ..Default::default()
            },
            speed: Speed::Standard,
        }),
    )
}

fn record(key: &str, model: &str, minute: u32, output: u64) -> AnswerRecord {
    AnswerRecord {
        lane: Lane::Main,
        key: key.to_string(),
        at: at(minute),
        model: model.to_string(),
        speed: Speed::Standard,
        usage: TokenUsage {
            output,
            ..Default::default()
        },
        reported_cost: None,
        started: None,
        completed: None,
    }
}

fn run(steps: Vec<Step>) -> Vec<SessionEvent> {
    let mut log = SessionLog::default();
    let mut events = Vec::new();
    for step in steps {
        match step {
            Step::Line(lane, cwd, record) => events.extend(log.events(
                &lane,
                ClaudeLine {
                    cwd: cwd.map(str::to_string),
                    record,
                    tasks: TaskChanges::default(),
                },
            )),
            Step::Reset(lane) => events.push(log.reset(&lane)),
        }
    }
    events
}

fn turn(lane: Lane, event: TurnEvent) -> SessionEvent {
    SessionEvent::Turn { lane, event }
}

fn model(lane: Lane, name: &str) -> SessionEvent {
    SessionEvent::Model {
        lane,
        model: name.to_string(),
    }
}

#[test]
fn claude_lines_become_session_events() {
    let rows: Vec<(&str, Vec<Step>, Vec<SessionEvent>)> = vec![
        (
            "first main line sets the cwd and opens the turn",
            vec![prompt(Lane::Main, Some("/a"), 0)],
            vec![
                SessionEvent::Cwd("/a".to_string()),
                turn(Lane::Main, TurnEvent::Open(at(0))),
            ],
        ),
        (
            "later main lines do not set the cwd again",
            vec![
                prompt(Lane::Main, Some("/a"), 0),
                prompt(Lane::Main, Some("/b"), 1),
            ],
            vec![
                SessionEvent::Cwd("/a".to_string()),
                turn(Lane::Main, TurnEvent::Open(at(0))),
                turn(Lane::Main, TurnEvent::Open(at(1))),
            ],
        ),
        (
            "a main reset lets the next line set the cwd",
            vec![
                prompt(Lane::Main, Some("/a"), 0),
                Step::Reset(Lane::Main),
                prompt(Lane::Main, Some("/b"), 1),
            ],
            vec![
                SessionEvent::Cwd("/a".to_string()),
                turn(Lane::Main, TurnEvent::Open(at(0))),
                SessionEvent::ResetLane(Lane::Main),
                SessionEvent::Cwd("/b".to_string()),
                turn(Lane::Main, TurnEvent::Open(at(1))),
            ],
        ),
        (
            "a subagent prompt touches the main turn and opens its own",
            vec![prompt(Lane::Subagent("a".to_string()), None, 0)],
            vec![
                turn(Lane::Main, TurnEvent::Touch(at(0))),
                turn(Lane::Subagent("a".to_string()), TurnEvent::Open(at(0))),
            ],
        ),
        (
            "a subagent title is ignored",
            vec![Step::Line(
                Lane::Subagent("a".to_string()),
                None,
                ClaudeRecord::Title("x".to_string()),
            )],
            vec![],
        ),
        (
            "an assistant answer starts at the previous record and opens the turn",
            vec![
                prompt(Lane::Main, None, 0),
                assistant(1, "m1", "m", None, 5),
            ],
            vec![
                turn(Lane::Main, TurnEvent::Open(at(0))),
                SessionEvent::Answer(AnswerRecord {
                    started: Some(at(0)),
                    completed: Some(at(1)),
                    ..record("0", "m", 1, 5)
                }),
                turn(Lane::Main, TurnEvent::Open(at(1))),
                model(Lane::Main, "m"),
            ],
        ),
        (
            "the same message again merges usage and moves its end",
            vec![
                prompt(Lane::Main, None, 0),
                assistant(1, "m1", "m", None, 5),
                assistant(2, "m1", "m", None, 9),
            ],
            vec![
                turn(Lane::Main, TurnEvent::Open(at(0))),
                SessionEvent::Answer(AnswerRecord {
                    started: Some(at(0)),
                    completed: Some(at(1)),
                    ..record("0", "m", 1, 5)
                }),
                turn(Lane::Main, TurnEvent::Open(at(1))),
                model(Lane::Main, "m"),
                SessionEvent::Answer(AnswerRecord {
                    started: Some(at(0)),
                    completed: Some(at(2)),
                    ..record("0", "m", 1, 9)
                }),
                turn(Lane::Main, TurnEvent::Touch(at(2))),
                model(Lane::Main, "m"),
            ],
        ),
        (
            "a synthetic model is not named",
            vec![assistant(1, "m1", "<synthetic>", None, 0)],
            vec![
                SessionEvent::Answer(AnswerRecord {
                    completed: Some(at(1)),
                    ..record("0", "<synthetic>", 1, 0)
                }),
                turn(Lane::Main, TurnEvent::Open(at(1))),
            ],
        ),
        (
            "a closing stop reason closes the turn",
            vec![assistant(1, "m1", "m", Some("end_turn"), 0)],
            vec![
                SessionEvent::Answer(AnswerRecord {
                    completed: Some(at(1)),
                    ..record("0", "m", 1, 0)
                }),
                turn(Lane::Main, TurnEvent::Close(at(1))),
                model(Lane::Main, "m"),
            ],
        ),
    ];
    for (name, steps, expected) in rows {
        assert_eq!(run(steps), expected, "{name}");
    }
}

#[test]
fn window_keeps_the_last_sixteen_messages() {
    let cases = [(16, "0"), (17, "17")];
    for (distinct, repeated_key) in cases {
        let mut steps: Vec<Step> = (0..distinct)
            .map(|index| assistant(index, &format!("m{index}"), "m", None, 0))
            .collect();
        steps.push(assistant(0, "m0", "m", None, 0));
        let last_key = run(steps).into_iter().rev().find_map(|event| match event {
            SessionEvent::Answer(answer) => Some(answer.key),
            _ => None,
        });
        assert_eq!(
            last_key.as_deref(),
            Some(repeated_key),
            "{distinct} distinct messages"
        );
    }
}

#[test]
fn window_entry_is_keyed_by_one_hash() {
    assert_eq!(
        std::mem::size_of::<WindowEntry>(),
        std::mem::size_of::<u64>() + std::mem::size_of::<AnswerRecord>()
    );
}

#[test]
fn missing_request_id_merges_with_an_empty_request_id() {
    let answers: Vec<AnswerRecord> = run(vec![
        prompt(Lane::Main, None, 0),
        assistant_with_request(1, "m1", None, 5),
        assistant_with_request(2, "m1", Some(""), 9),
    ])
    .into_iter()
    .filter_map(|event| match event {
        SessionEvent::Answer(answer) => Some(answer),
        _ => None,
    })
    .collect();
    assert_eq!(answers.len(), 2);
    assert_eq!(answers[0].key, "0");
    assert_eq!(answers[1].key, "0");
    assert_eq!(answers[1].usage.output, 9);
    assert_eq!(answers[1].completed, Some(at(2)));
}
