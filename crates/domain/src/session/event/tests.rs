use super::*;
use crate::session::Provider;
use chrono::{TimeDelta, TimeZone};
use magic_island_pricing::PriceTable;

const ID: &str = "abcdef0123456789";
const OPUS: &str = "claude-opus-5-5";

fn at(minutes: i64) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 1, 10, 0, 0).unwrap() + TimeDelta::minutes(minutes)
}

fn fresh() -> Session {
    Session::new(Provider::OpenCode, ID.to_string())
}

fn answer(key: &str, output: u64, reported_cost: Option<f64>) -> AnswerRecord {
    AnswerRecord {
        lane: Lane::Main,
        key: key.to_string(),
        at: at(0),
        model: OPUS.to_string(),
        speed: Speed::Standard,
        usage: TokenUsage {
            input: 1_000_000,
            output,
            ..Default::default()
        },
        reported_cost,
        started: None,
        completed: None,
    }
}

fn side(child: &str) -> Lane {
    Lane::Child(child.to_string())
}

#[test]
fn title_and_cwd_events_name_the_session() {
    let cases = [
        (
            SessionEvent::Title {
                lane: Lane::Main,
                title: "T".to_string(),
            },
            "T",
        ),
        (
            SessionEvent::Title {
                lane: side("c"),
                title: "T".to_string(),
            },
            "abcdef01",
        ),
        (SessionEvent::Cwd("/a/b".to_string()), "b"),
    ];
    for (event, name) in cases {
        let mut session = fresh();
        session.apply_event(event);
        assert_eq!(session.name(), name);
    }
}

#[test]
fn main_totals_win_over_the_price_table() {
    let mut session = fresh();
    session.apply_events([
        SessionEvent::Answer(answer("m1", 0, None)),
        SessionEvent::Totals {
            lane: Lane::Main,
            totals: Some(SessionTotals {
                model: None,
                reported_cost: 2.5,
            }),
        },
    ]);
    assert_eq!(session.cost_total(&PriceTable::embedded()), 2.5);
}

#[test]
fn side_totals_belong_to_their_child_only() {
    let mut session = fresh();
    session.apply_event(SessionEvent::Totals {
        lane: side("c"),
        totals: Some(SessionTotals {
            model: None,
            reported_cost: 1.25,
        }),
    });
    assert_eq!(session.sub_session_cost("c"), 1.25);
    assert_eq!(session.sub_session_cost("x"), 0.0);
}

#[test]
fn main_turn_event_opens_the_session_turn() {
    let mut session = fresh();
    session.apply_event(SessionEvent::Turn {
        lane: Lane::Main,
        event: TurnEvent::Open(at(0)),
    });
    assert_eq!(session.running_since(at(1)), Some(at(0)));
}

#[test]
fn side_turn_event_opens_only_the_child_turn() {
    let mut session = fresh();
    session.apply_event(SessionEvent::Turn {
        lane: side("c"),
        event: TurnEvent::Open(at(0)),
    });
    assert_eq!(session.turn().running_since(at(1)), None);
    assert_eq!(session.running_since(at(1)), Some(at(0)));
}

#[test]
fn restart_event_replaces_the_open_turn() {
    let mut session = fresh();
    session.apply_events([
        SessionEvent::Turn {
            lane: Lane::Main,
            event: TurnEvent::Open(at(0)),
        },
        SessionEvent::RestartTurn {
            lane: Lane::Main,
            at: at(1),
        },
    ]);
    assert_eq!(session.running_since(at(2)), Some(at(1)));
}

#[test]
fn hold_event_keeps_the_turn_running() {
    let cases = [(Some(TimeDelta::minutes(60)), Some(at(0))), (None, None)];
    for (quiet_limit, running) in cases {
        let mut session = fresh();
        session.apply_events([
            SessionEvent::Turn {
                lane: Lane::Main,
                event: TurnEvent::Open(at(0)),
            },
            SessionEvent::Hold {
                lane: Lane::Main,
                quiet_limit,
            },
        ]);
        assert_eq!(session.running_since(at(30)), running);
    }
}

#[test]
fn answers_are_keyed_by_message_id() {
    let cases = [(vec!["m1", "m1"], 1), (vec!["m1", "m2"], 2)];
    for (keys, count) in cases {
        let mut session = fresh();
        session.apply_events(
            keys.into_iter()
                .map(|key| SessionEvent::Answer(answer(key, 0, None))),
        );
        assert_eq!(session.message_count(), count);
    }
}

#[test]
fn second_answer_with_the_same_key_replaces_the_first() {
    let mut session = fresh();
    session.apply_events([
        SessionEvent::Answer(answer("m1", 10, None)),
        SessionEvent::Answer(answer("m1", 20, None)),
    ]);
    let outputs: Vec<u64> = session
        .answers_between(at(-1), at(1))
        .map(|answer| answer.usage.output)
        .collect();
    assert_eq!(outputs, vec![20]);
}

#[test]
fn answer_touches_no_turn() {
    let mut session = fresh();
    session.apply_event(SessionEvent::Answer(answer("m1", 0, None)));
    assert_eq!(session.turn().last_activity(), None);
}

#[test]
fn reported_cost_of_an_answer_is_kept() {
    let mut session = fresh();
    session.apply_event(SessionEvent::Answer(answer("m1", 0, Some(0.4))));
    let reported = session
        .answers_between(at(-1), at(1))
        .next()
        .and_then(|answer| answer.reported)
        .expect("the answer keeps its reported cost");
    assert!((reported - 0.4).abs() < 1e-6);
}

fn subagent(agent: &str) -> Lane {
    Lane::Subagent(agent.to_string())
}

#[test]
fn model_event_names_the_main_session() {
    let mut session = fresh();
    session.apply_event(SessionEvent::Model {
        lane: Lane::Main,
        model: "m".to_string(),
    });
    assert_eq!(session.model(), Some("m"));
}

#[test]
fn subagent_model_stays_with_its_subagent() {
    let mut session = fresh();
    session.apply_events([
        SessionEvent::Turn {
            lane: subagent("a"),
            event: TurnEvent::Open(at(0)),
        },
        SessionEvent::Model {
            lane: subagent("a"),
            model: "m".to_string(),
        },
    ]);
    let running = session.running_subagents(at(1));
    assert_eq!(running[0].model, Some("m"));
    assert_eq!(session.model(), None);
}

#[test]
fn subagent_turn_is_not_the_own_turn() {
    let mut session = fresh();
    session.apply_event(SessionEvent::Turn {
        lane: subagent("a"),
        event: TurnEvent::Open(at(0)),
    });
    assert_eq!(session.own_running_since(at(1)), None);
    assert_eq!(session.running_since(at(1)), Some(at(0)));
    assert!(session.running_sub_sessions(at(1)).is_empty());
}

#[test]
fn child_turn_is_an_own_sub_session_not_a_subagent() {
    let mut session = fresh();
    session.apply_event(SessionEvent::Turn {
        lane: side("c"),
        event: TurnEvent::Open(at(0)),
    });
    assert_eq!(session.own_running_since(at(1)), Some(at(0)));
    assert!(session.running_subagents(at(1)).is_empty());
    assert_eq!(session.running_sub_sessions(at(1))[0].agent, "c");
}

#[test]
fn subagent_answer_costs_its_subagent_not_the_session() {
    let mut session = fresh();
    session.apply_event(SessionEvent::Answer(AnswerRecord {
        lane: subagent("a"),
        started: Some(at(0)),
        completed: Some(at(2)),
        ..answer("m1", 1_000, Some(0.5))
    }));
    assert!(session.subagent_cost("a", &PriceTable::embedded()) > 0.0);
    assert_eq!(session.own_answer_speed(at(-60), at(60)).output_tokens, 0);
}

#[test]
fn answer_keys_are_per_lane() {
    let mut session = fresh();
    session.apply_events([
        SessionEvent::Answer(answer("k", 0, None)),
        SessionEvent::Answer(AnswerRecord {
            lane: subagent("a"),
            ..answer("k", 0, None)
        }),
    ]);
    assert_eq!(session.message_count(), 2);
}

#[test]
fn reset_main_lane_clears_the_session() {
    let mut session = fresh();
    session.apply_events([
        SessionEvent::Title {
            lane: Lane::Main,
            title: "T".to_string(),
        },
        SessionEvent::Cwd("/x/y".to_string()),
        SessionEvent::Model {
            lane: Lane::Main,
            model: "m".to_string(),
        },
        SessionEvent::Turn {
            lane: Lane::Main,
            event: TurnEvent::Open(at(0)),
        },
        SessionEvent::Answer(answer("m1", 0, None)),
        SessionEvent::ResetLane(Lane::Main),
    ]);
    assert_eq!(session.name(), "abcdef01");
    assert_eq!(session.model(), None);
    assert_eq!(session.turn().last_activity(), None);
    assert_eq!(session.message_count(), 0);
}

#[test]
fn reset_subagent_lane_keeps_the_other_subagent() {
    let mut session = fresh();
    session.apply_events([
        SessionEvent::Turn {
            lane: subagent("a"),
            event: TurnEvent::Open(at(0)),
        },
        SessionEvent::Turn {
            lane: subagent("b"),
            event: TurnEvent::Open(at(0)),
        },
        SessionEvent::Answer(AnswerRecord {
            lane: subagent("a"),
            ..answer("m1", 0, None)
        }),
        SessionEvent::ResetLane(subagent("a")),
    ]);
    let names: Vec<&str> = session
        .running_subagents(at(1))
        .iter()
        .map(|running| running.agent)
        .collect();
    assert_eq!(names, vec!["b"]);
    assert_eq!(session.message_count(), 0);
}

fn two_priced_models() -> PriceTable {
    PriceTable::from_json(
        r#"{"models":{"claude-opus-5-5":{"input":1.0,"output":0.0,"cache_read":0.0,"cache_write_5m":0.0,"cache_write_1h":0.0},"claude-haiku-5-5":{"input":2.0,"output":0.0,"cache_read":0.0,"cache_write_5m":0.0,"cache_write_1h":0.0}},"families":{}}"#,
    )
    .expect("valid price table")
}

#[test]
fn subagent_cost_uses_the_subagents_own_model_price() {
    let mut session = fresh();
    session.apply_events([
        SessionEvent::Answer(answer("m1", 0, None)),
        SessionEvent::Answer(AnswerRecord {
            lane: subagent("a"),
            model: "claude-haiku-5-5".to_string(),
            started: Some(at(0)),
            completed: Some(at(2)),
            ..answer("m2", 0, None)
        }),
    ]);
    let cost = session.subagent_cost("a", &two_priced_models());
    assert!((cost - 2.0).abs() < 1e-9, "{cost}");
}
