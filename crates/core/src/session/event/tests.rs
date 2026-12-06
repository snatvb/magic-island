use super::*;
use crate::pricing::PriceTable;
use crate::session::Provider;
use chrono::{TimeDelta, TimeZone};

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
    Lane::Side(child.to_string())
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
    let cases = [(true, Some(at(0))), (false, None)];
    for (held, running) in cases {
        let mut session = fresh();
        session.apply_events([
            SessionEvent::Turn {
                lane: Lane::Main,
                event: TurnEvent::Open(at(0)),
            },
            SessionEvent::Hold {
                lane: Lane::Main,
                held,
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
