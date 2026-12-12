use chrono::{DateTime, TimeZone, Utc};

use super::{Reply, Script, Step, reported_events};
use crate::session::{AnswerRecord, Lane, SessionEvent};
use crate::turn::TurnEvent;
use magic_island_pricing::{Speed, TokenUsage};

const MODEL: &str = "m";

enum Call {
    Step(Lane, Step),
    Reported(AnswerRecord, Option<&'static str>),
}

fn at(minute: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 6, 10, minute, 0)
        .single()
        .expect("valid time")
}

fn reply(minute: u32, key: &str, closes: bool, output: u64) -> Call {
    Call::Step(
        Lane::Main,
        Step::Reply(Reply {
            at: at(minute),
            key: key.to_string(),
            model: MODEL.to_string(),
            closes,
            usage: TokenUsage {
                output,
                ..TokenUsage::default()
            },
            speed: Speed::Standard,
        }),
    )
}

fn prompt(lane: Lane, minute: u32) -> Call {
    Call::Step(lane, Step::Prompt { at: at(minute) })
}

fn record(
    key: &str,
    minute: u32,
    output: u64,
    started: Option<u32>,
    completed: Option<u32>,
) -> AnswerRecord {
    AnswerRecord {
        lane: Lane::Main,
        key: key.to_string(),
        at: at(minute),
        model: MODEL.to_string(),
        speed: Speed::Standard,
        usage: TokenUsage {
            output,
            ..TokenUsage::default()
        },
        reported_cost: None,
        started: started.map(at),
        completed: completed.map(at),
    }
}

fn turn(lane: Lane, event: TurnEvent) -> SessionEvent {
    SessionEvent::Turn { lane, event }
}

fn model(lane: Lane) -> SessionEvent {
    SessionEvent::Model {
        lane,
        model: MODEL.to_string(),
    }
}

fn run(calls: Vec<Call>) -> Vec<SessionEvent> {
    let mut script = Script::default();
    let mut events = Vec::new();
    for call in calls {
        events = match call {
            Call::Step(lane, step) => script.events(&lane, step),
            Call::Reported(answer, child) => reported_events(answer, child),
        };
    }
    events
}

#[test]
fn script_and_reported_events_build_session_events() {
    let subagent = || Lane::Subagent("s".to_string());
    let cases: Vec<(&str, Vec<Call>, Vec<SessionEvent>)> = vec![
        (
            "main prompt opens the turn",
            vec![prompt(Lane::Main, 0)],
            vec![turn(Lane::Main, TurnEvent::Open(at(0)))],
        ),
        (
            "open reply records the answer and keeps the turn open",
            vec![prompt(Lane::Main, 0), reply(1, "a", false, 5)],
            vec![
                SessionEvent::Answer(record("a", 1, 5, Some(0), Some(1))),
                turn(Lane::Main, TurnEvent::Open(at(1))),
                model(Lane::Main),
            ],
        ),
        (
            "same key merges usage and closes the turn",
            vec![
                prompt(Lane::Main, 0),
                reply(1, "a", false, 5),
                reply(2, "a", true, 9),
            ],
            vec![
                SessionEvent::Answer(record("a", 1, 9, Some(0), Some(2))),
                turn(Lane::Main, TurnEvent::Close(at(2))),
                model(Lane::Main),
            ],
        ),
        (
            "subagent prompt touches main and opens its own lane",
            vec![prompt(subagent(), 0)],
            vec![
                turn(Lane::Main, TurnEvent::Touch(at(0))),
                turn(subagent(), TurnEvent::Open(at(0))),
            ],
        ),
        (
            "interrupt closes the main turn",
            vec![Call::Step(Lane::Main, Step::Interrupt { at: at(1) })],
            vec![turn(Lane::Main, TurnEvent::Close(at(1)))],
        ),
        (
            "subagent touch also touches the main turn",
            vec![Call::Step(subagent(), Step::Touch { at: at(1) })],
            vec![
                turn(Lane::Main, TurnEvent::Touch(at(1))),
                turn(subagent(), TurnEvent::Touch(at(1))),
            ],
        ),
        (
            "subagent title is dropped",
            vec![Call::Step(subagent(), Step::Title("x".to_string()))],
            vec![],
        ),
        (
            "reported answer also touches the child lane",
            vec![Call::Reported(
                record("r", 3, 5, Some(2), Some(3)),
                Some("c"),
            )],
            vec![
                SessionEvent::Answer(record("r", 3, 5, Some(2), Some(3))),
                model(Lane::Main),
                turn(Lane::Main, TurnEvent::Touch(at(3))),
                turn(Lane::Child("c".to_string()), TurnEvent::Touch(at(3))),
            ],
        ),
    ];
    for (name, calls, expected) in cases {
        assert_eq!(run(calls), expected, "{name}");
    }
}
