use chrono::{DateTime, Utc};

use super::*;
use crate::record::CodexMeta;
use magic_island_core::pricing::TokenUsage;
use magic_island_core::session::{Provider, Session};

enum Step {
    Record(Lane, CodexRecord),
    Reset(Lane),
}

fn at(clock: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(&format!("2026-12-01T{clock}Z"))
        .unwrap()
        .with_timezone(&Utc)
}

fn usage() -> TokenUsage {
    TokenUsage {
        input: 100,
        output: 10,
        ..Default::default()
    }
}

fn meta(cwd: &str) -> CodexRecord {
    CodexRecord::Meta(CodexMeta {
        id: "session".to_string(),
        cwd: Some(cwd.to_string()),
        parent: None,
        agent_name: None,
    })
}

fn turn_context(model: &str, speed: Speed) -> CodexRecord {
    CodexRecord::TurnContext {
        at: at("09:59:59"),
        model: model.to_string(),
        speed,
    }
}

fn usage_record(clock: &str, response_id: &str) -> CodexRecord {
    CodexRecord::Usage {
        at: at(clock),
        response_id: response_id.to_string(),
        usage: usage(),
    }
}

fn main_turn(event: TurnEvent) -> SessionEvent {
    SessionEvent::Turn {
        lane: Lane::Main,
        event,
    }
}

fn answer(response_id: &str, completed: &str, started: Option<&str>, speed: Speed) -> SessionEvent {
    SessionEvent::Answer(AnswerRecord {
        lane: Lane::Main,
        key: response_id.to_string(),
        at: at(completed),
        model: "gpt-test".to_string(),
        speed,
        usage: usage(),
        reported_cost: None,
        started: started.map(at),
        completed: Some(at(completed)),
    })
}

#[test]
fn a_turn_with_two_answers_becomes_events() {
    let mut log = CodexLog::default();
    let actual: Vec<SessionEvent> = [
        meta("/work"),
        turn_context("gpt-test", Speed::Standard),
        CodexRecord::TaskStarted { at: at("10:00:00") },
        CodexRecord::Input { at: at("10:00:01") },
        usage_record("10:00:05", "resp_a"),
        CodexRecord::Input { at: at("10:00:06") },
        usage_record("10:00:09", "resp_b"),
        CodexRecord::TaskEnded { at: at("10:00:10") },
    ]
    .into_iter()
    .flat_map(|record| log.events(&Lane::Main, record))
    .collect();
    assert_eq!(
        actual,
        vec![
            SessionEvent::Cwd("/work".to_string()),
            SessionEvent::Model {
                lane: Lane::Main,
                model: "gpt-test".to_string(),
            },
            main_turn(TurnEvent::Open(at("10:00:00"))),
            main_turn(TurnEvent::Touch(at("10:00:01"))),
            answer("resp_a", "10:00:05", Some("10:00:01"), Speed::Standard),
            main_turn(TurnEvent::Touch(at("10:00:05"))),
            main_turn(TurnEvent::Touch(at("10:00:06"))),
            answer("resp_b", "10:00:09", Some("10:00:06"), Speed::Standard),
            main_turn(TurnEvent::Touch(at("10:00:09"))),
            main_turn(TurnEvent::Close(at("10:00:10"))),
        ]
    );
}

#[test]
fn answer_fields_follow_lane_state() {
    let sub = Lane::Subagent("sub".to_string());
    let cases: Vec<(&str, Vec<Step>, Vec<SessionEvent>)> = vec![
        (
            "usage before any turn_context only touches",
            vec![Step::Record(Lane::Main, usage_record("10:00:05", "resp_a"))],
            vec![main_turn(TurnEvent::Touch(at("10:00:05")))],
        ),
        (
            "priority tier makes the answer fast",
            vec![
                Step::Record(Lane::Main, turn_context("gpt-test", Speed::Fast)),
                Step::Record(Lane::Main, usage_record("10:00:05", "resp_a")),
            ],
            vec![
                answer("resp_a", "10:00:05", None, Speed::Fast),
                main_turn(TurnEvent::Touch(at("10:00:05"))),
            ],
        ),
        (
            "a subagent turn_context does not reach main",
            vec![
                Step::Record(sub, turn_context("gpt-sub", Speed::Standard)),
                Step::Record(Lane::Main, usage_record("10:00:05", "resp_a")),
            ],
            vec![main_turn(TurnEvent::Touch(at("10:00:05")))],
        ),
        (
            "task_started starts the answer",
            vec![
                Step::Record(Lane::Main, turn_context("gpt-test", Speed::Standard)),
                Step::Record(Lane::Main, CodexRecord::TaskStarted { at: at("10:00:00") }),
                Step::Record(Lane::Main, usage_record("10:00:05", "resp_a")),
            ],
            vec![
                answer("resp_a", "10:00:05", Some("10:00:00"), Speed::Standard),
                main_turn(TurnEvent::Touch(at("10:00:05"))),
            ],
        ),
        (
            "an input stamped after the answer does not start it",
            vec![
                Step::Record(Lane::Main, turn_context("gpt-test", Speed::Standard)),
                Step::Record(Lane::Main, CodexRecord::Input { at: at("10:00:07") }),
                Step::Record(Lane::Main, usage_record("10:00:05", "resp_a")),
            ],
            vec![
                answer("resp_a", "10:00:05", None, Speed::Standard),
                main_turn(TurnEvent::Touch(at("10:00:05"))),
            ],
        ),
        (
            "reset forgets the model",
            vec![
                Step::Record(Lane::Main, turn_context("gpt-test", Speed::Standard)),
                Step::Reset(Lane::Main),
                Step::Record(Lane::Main, usage_record("10:00:05", "resp_a")),
            ],
            vec![main_turn(TurnEvent::Touch(at("10:00:05")))],
        ),
    ];
    for (name, steps, expected) in cases {
        let mut log = CodexLog::default();
        let mut last = Vec::new();
        for step in steps {
            last = match step {
                Step::Record(lane, record) => log.events(&lane, record),
                Step::Reset(lane) => vec![log.reset(&lane)],
            };
        }
        assert_eq!(last, expected, "{name}");
    }
}

#[test]
fn a_subagent_keeps_the_waiting_main_turn_running_past_ten_minutes() {
    let sub = Lane::Subagent("sub".to_string());
    let mut steps = vec![
        (Lane::Main, turn_context("gpt-test", Speed::Standard)),
        (Lane::Main, CodexRecord::TaskStarted { at: at("10:00:00") }),
        (Lane::Main, usage_record("10:01:00", "resp_p1")),
        (sub.clone(), turn_context("gpt-test", Speed::Standard)),
        (sub.clone(), CodexRecord::TaskStarted { at: at("10:01:00") }),
    ];
    for (minute, response_id) in [(4, "c1"), (7, "c2"), (10, "c3"), (13, "c4"), (16, "c5")] {
        steps.push((
            sub.clone(),
            usage_record(&format!("10:{minute:02}:00"), response_id),
        ));
    }
    steps.push((Lane::Main, CodexRecord::Input { at: at("10:16:00") }));
    steps.push((Lane::Main, usage_record("10:17:00", "resp_p2")));
    let mut session = Session::new(Provider::Codex, "session".to_string());
    let mut log = CodexLog::default();
    for (lane, record) in steps {
        session.apply_events(log.events(&lane, record));
    }
    assert_eq!(
        session.turn().running_since(at("10:18:00")),
        Some(at("10:00:00"))
    );
    assert_eq!(session.running_since(at("10:18:00")), Some(at("10:00:00")));
}
