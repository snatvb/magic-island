use super::*;

#[test]
fn streaming_answer_with_same_id_counts_once_and_costs_the_last() {
    let first =
        r#"{"time":{"created":1764670000000},"model":{"id":"test-model"},"tokens":{"output":100}}"#;
    let second =
        r#"{"time":{"created":1764670000000},"model":{"id":"test-model"},"tokens":{"output":300}}"#;
    let mut store = OpenCodeStore::default();
    for json in [first, second] {
        let parsed = parse_answer("s1", "m1", json).expect("valid answer");
        store.apply_answer(parsed);
    }
    let session = session(&store, "s1");
    assert_eq!(session.message_count(), 1);
    let cost = session.cost_total(&priced_table());
    assert!(within(cost, 300.0e-6), "{cost:?}");
}

#[test]
fn reported_price_is_used_when_the_model_is_unpriced() {
    let store = store_with_answers([answer(
        "s1",
        "m1",
        "gateway/qwen3.8-flash-next",
        usage(100, 20),
        0.5,
    )]);
    let session = session(&store, "s1");
    let prices = PriceTable::embedded();
    let cost = session.cost_total(&prices);
    assert!(within(cost, 0.5), "{cost:?}");
    assert!(
        tally_with_floor(session, &prices, at(0, 0))
            .unpriced_models
            .is_empty()
    );
}

#[test]
fn override_beats_the_reported_price() {
    let store = store_with_answers([answer(
        "s1",
        "m1",
        "gateway/qwen3.8-flash-next",
        usage(1_000_000, 0),
        0.5,
    )]);
    let mut prices = PriceTable::embedded();
    prices.set_price_settings(
        std::collections::BTreeMap::from([(
            "gateway/qwen3.8-flash-next".to_string(),
            magic_island_pricing::ModelPrice {
                input: 2.0,
                ..magic_island_pricing::ModelPrice::default()
            }
            .into(),
        )])
        .into(),
    );
    let cost = session(&store, "s1").cost_total(&prices);
    assert!(within(cost, 2.0), "{cost:?}");
}

#[test]
fn zero_reported_price_falls_back_to_the_builtin_table() {
    let store = store_with_answers([answer(
        "s1",
        "m1",
        "claude-opus-5-5",
        usage(1_000_000, 0),
        0.0,
    )]);
    let cost = session(&store, "s1").cost_total(&PriceTable::embedded());
    assert!(within(cost, 4.0), "{cost:?}");
}

#[test]
fn zero_reported_price_on_an_unknown_model_costs_nothing_and_is_unpriced() {
    let store = store_with_answers([answer("s1", "m1", "gateway/unknown-x", usage(0, 500), 0.0)]);
    let session = session(&store, "s1");
    let prices = PriceTable::embedded();
    let cost = session.cost_total(&prices);
    assert!(within(cost, 0.0), "{cost:?}");
    assert_eq!(
        tally_with_floor(session, &prices, at(0, 0)).unpriced_models,
        std::collections::BTreeSet::from(["gateway/unknown-x".to_string()])
    );
}

#[test]
fn a_session_running_over_monday_without_an_opencode_price_counts_only_this_weeks_answers() {
    let mut store = OpenCodeStore::default();
    store.apply_session(row("s1", None, None, None, Some(at(9, 0)), None));
    store.apply_answer(OpenCodeAnswer {
        at: at(9, 0) - chrono::TimeDelta::days(1),
        ..answer("s1", "sunday", "claude-opus-5-5", usage(1_000_000, 0), 0.0)
    });
    store.apply_answer(OpenCodeAnswer {
        at: at(9, 30),
        ..answer("s1", "monday", "claude-opus-5-5", usage(1_000_000, 0), 0.0)
    });
    store.forget_inactive(at(0, 0), at(9, 31));
    let cost = session(&store, "s1").cost_total(&PriceTable::embedded());
    assert!(
        within(cost, 4.0),
        "an island running over Monday must show what a restart shows, this week's answers: {cost:?}"
    );
}

#[test]
fn a_model_reported_in_one_answer_and_not_in_another_still_flags_the_zero_answer() {
    let store = store_with_answers([
        answer("s1", "priced", "gateway/mixed", usage(0, 1_000), 0.5),
        answer("s1", "free", "gateway/mixed", usage(0, 5_000_000), 0.0),
    ]);
    let prices = PriceTable::embedded();
    let snapshot = build_snapshot(
        store.sessions(),
        SnapshotInput {
            links: &[],
            prices: &prices,
            limits: SnapshotLimits::default(),
            now: at(10, 5),
            tz: &Utc,
            windows: SpeedWindows::default(),
            period: Period::default(),
            ledger: None,
            memory: Memory::empty(),
            cache_reads: CacheReads::default(),
        },
    );
    assert!(within(snapshot.today_usd, 0.5), "{:?}", snapshot.today_usd);
    assert!(
        snapshot.unpriced_models.contains("gateway/mixed"),
        "an answer of 5M tokens is counted as $0 and the model is not flagged: unpriced = {:?}",
        snapshot.unpriced_models
    );
}

#[test]
fn an_old_answer_without_a_price_does_not_flag_a_model_priced_this_week() {
    let mut store = OpenCodeStore::default();
    store.apply_session(row("s", None, None, None, Some(at(10, 0)), Some(at(10, 1))));
    store.apply_answer(OpenCodeAnswer {
        at: stamp("2026-09-30T10:00:00.000Z"),
        ..answer("s", "old", "gateway/mixed", usage(0, 5_000_000), 0.0)
    });
    store.apply_answer(answer("s", "new", "gateway/mixed", usage(0, 10), 0.1));
    let snapshot = build_snapshot(
        store.sessions(),
        SnapshotInput {
            links: &[],
            prices: &PriceTable::embedded(),
            limits: SnapshotLimits::default(),
            now: at(10, 2),
            tz: &Utc,
            windows: SpeedWindows::default(),
            period: Period::default(),
            ledger: None,
            memory: Memory::empty(),
            cache_reads: CacheReads::default(),
        },
    );
    eprintln!(
        "k5c: unpriced {:?}, week ${:.2}",
        snapshot.unpriced_models, snapshot.week_usd
    );
    assert!(
        snapshot.unpriced_models.is_empty(),
        "every answer this week is priced by OpenCode, yet the model is flagged by an answer from two months ago"
    );
}
