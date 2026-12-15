use super::*;
use crate::session::script::reported_events;
use crate::turn::TurnEvent;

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

fn usage(input: u64, output: u64) -> TokenUsage {
    TokenUsage {
        input,
        output,
        cache_read: 0,
        cache_write_5m: 0,
        cache_write_1h: 0,
    }
}

fn within(cost: f64, expected: f64) -> bool {
    (cost - expected).abs() < 1e-9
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
fn name_falls_back_to_id_prefix() {
    assert_eq!(new_session().name(), "abcdef01");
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

fn answer_on(lane: Lane, key: &str, at: DateTime<Utc>, output: u64) -> AnswerRecord {
    AnswerRecord {
        lane,
        key: key.to_string(),
        at,
        model: OPUS.to_string(),
        speed: Speed::Standard,
        usage: usage(0, output),
        reported_cost: None,
        started: Some(at),
        completed: Some(at),
    }
}

#[test]
fn shrink_to_fit_frees_spare_slots_and_keeps_every_answer() {
    let mut session = new_session();
    for n in 0..5u32 {
        session.apply_event(SessionEvent::Answer(answer_on(
            Lane::Main,
            &format!("m{n}"),
            at(10, 0, n),
            10,
        )));
    }
    for n in 0..3u32 {
        session.apply_event(SessionEvent::Answer(answer_on(
            Lane::Subagent("a1".to_string()),
            &format!("s{n}"),
            at(10, 1, n),
            4,
        )));
    }
    let prices = PriceTable::embedded();
    let count_before = session.message_count();
    let cost_before = session.cost_total(&prices);
    session.shrink_to_fit();
    assert_eq!(session.spare_answer_slots(), 0);
    assert_eq!(session.message_count(), count_before);
    assert!(within(session.cost_total(&prices), cost_before));
}

#[test]
fn shrink_to_fit_of_a_session_without_answers_keeps_it_empty() {
    let mut session = new_session();
    session.shrink_to_fit();
    assert_eq!(session.spare_answer_slots(), 0);
    assert_eq!(session.message_count(), 0);
}

#[test]
fn group_members_merge_into_one_name_and_the_sum_is_preserved() {
    let mut prices = PriceTable::embedded();
    prices.set_price_settings(magic_island_pricing::PriceSettings {
        prices: std::collections::BTreeMap::from([(
            "local".to_string(),
            magic_island_pricing::ModelPrice {
                input: 1.0,
                ..Default::default()
            }
            .into(),
        )]),
        groups: std::collections::BTreeMap::from([(
            "local".to_string(),
            vec![OPUS.to_string(), "claude-sonnet-5-5".to_string()],
        )]),
    });
    let mut session = new_session();
    for (n, model) in [(0, OPUS), (1, "claude-sonnet-5-5")] {
        session.apply_event(SessionEvent::Answer(AnswerRecord {
            lane: Lane::Main,
            key: format!("m{n}"),
            at: at(10, 0, n),
            model: model.to_string(),
            speed: Speed::Standard,
            usage: usage(1_000_000, 0),
            reported_cost: None,
            started: Some(at(10, 0, n)),
            completed: Some(at(10, 0, n)),
        }));
    }
    let shares = session.cost_by_model_between(&prices, at(9, 0, 0), at(11, 0, 0));
    assert_eq!(shares.len(), 1, "{shares:?}");
    assert_eq!(shares[0].0, "local");
    assert!(within(shares[0].1, 2.0), "{:?}", shares[0]);
    assert!(within(shares[0].1, session.cost_total(&prices)));
}

#[test]
fn five_pushes_leave_spare_answer_slots_before_the_shrink() {
    let mut session = new_session();
    for n in 0..5u32 {
        session.apply_event(SessionEvent::Answer(answer_on(
            Lane::Main,
            &format!("m{n}"),
            at(10, 0, n),
            10,
        )));
    }
    assert!(
        session.spare_answer_slots() > 0,
        "{}",
        session.spare_answer_slots()
    );
}

#[test]
fn forgetting_keeps_the_answer_at_the_cutoff_and_drops_the_one_before() {
    let mut session = new_session();
    session.apply_event(SessionEvent::Answer(answer_on(
        Lane::Main,
        "early",
        at(9, 59, 59),
        1,
    )));
    session.apply_event(SessionEvent::Answer(answer_on(
        Lane::Main,
        "at-cutoff",
        at(10, 0, 0),
        2,
    )));
    session.forget_answers_before(at(10, 0, 0));
    let outputs: Vec<u64> = session.usages().map(|usage| usage.output).collect();
    assert_eq!(outputs, vec![2]);
}

#[test]
fn forgetting_answers_drops_the_sub_session_links_to_them() {
    let mut session = new_session();
    session.apply_event(SessionEvent::Answer(answer_on(
        Lane::Main,
        "k",
        at(10, 0, 0),
        7,
    )));
    session.apply_event(SessionEvent::SubSessionAnswer {
        child: "child".to_string(),
        key: "k".to_string(),
    });
    let linked: Vec<u64> = session
        .sub_session_usages("child")
        .map(|usage| usage.output)
        .collect();
    assert_eq!(linked, vec![7]);
    session.forget_answers_before(at(10, 0, 30));
    session.apply_event(SessionEvent::Answer(answer_on(
        Lane::Main,
        "k",
        at(10, 5, 0),
        9,
    )));
    let linked: Vec<u64> = session
        .sub_session_usages("child")
        .map(|usage| usage.output)
        .collect();
    assert_eq!(linked, Vec::<u64>::new());
}
