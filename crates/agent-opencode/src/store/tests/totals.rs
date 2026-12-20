use super::*;

#[test]
fn the_session_row_totals_cost_the_session_whole_and_not_the_stored_answers() {
    let mut store = OpenCodeStore::default();
    store.apply_answer(answer(
        "s1",
        "m1",
        "gateway/unknown-x",
        usage(0, 5_000_000),
        0.0,
    ));
    store.apply_session(row_with_totals(
        "s1",
        None,
        None,
        None,
        Some(at(10, 0)),
        Some(at(10, 5)),
        Some(totals(Some("gateway/unknown-x"), 8.0)),
    ));
    let cost = session(&store, "s1").cost_total(&PriceTable::embedded());
    assert!(
        within(cost, 8.0),
        "the row must cost OpenCode's own whole-session total: {cost:?}"
    );
}

#[test]
fn an_own_price_never_re_prices_the_session_cost_opencode_reported() {
    let mut store = OpenCodeStore::default();
    store.apply_session(row_with_totals(
        "s1",
        None,
        None,
        None,
        Some(at(10, 0)),
        Some(at(10, 5)),
        Some(totals(Some("gateway/qwen3.8-flash-next"), 5.0)),
    ));
    let mut prices = PriceTable::embedded();
    prices.set_price_settings(
        std::collections::BTreeMap::from([(
            "gateway/qwen3.8-flash-next".to_string(),
            magic_island_pricing::ModelPrice {
                input: 1.0,
                ..magic_island_pricing::ModelPrice::default()
            }
            .into(),
        )])
        .into(),
    );
    let cost = session(&store, "s1").cost_total(&prices);
    assert!(
        within(cost, 5.0),
        "the row is OpenCode's own session cost; an own price never re-prices it: {cost:?}"
    );
}

#[test]
fn session_totals_without_a_reported_cost_fall_back_to_the_stored_answers() {
    let mut store = OpenCodeStore::default();
    store.apply_session(row_with_totals(
        "s1",
        None,
        None,
        None,
        Some(at(10, 0)),
        Some(at(10, 5)),
        Some(totals(Some("claude-opus-5-5"), 0.0)),
    ));
    store.apply_answer(answer(
        "s1",
        "m1",
        "claude-opus-5-5",
        usage(1_000_000, 0),
        0.0,
    ));
    let cost = session(&store, "s1").cost_total(&PriceTable::embedded());
    assert!(
        within(cost, 4.0),
        "OpenCode did not price the session: the row is the stored answers priced one by one: {cost:?}"
    );
}

#[test]
fn session_totals_without_a_model_use_the_reported_cost_and_never_a_price() {
    let mut store = OpenCodeStore::default();
    store.apply_session(row_with_totals(
        "s1",
        None,
        None,
        None,
        Some(at(10, 0)),
        Some(at(10, 5)),
        Some(totals(None, 3.0)),
    ));
    let mut prices = PriceTable::embedded();
    prices.set_price_settings(
        std::collections::BTreeMap::from([(
            "claude-opus-5-5".to_string(),
            magic_island_pricing::ModelPrice {
                input: 9.0,
                ..magic_island_pricing::ModelPrice::default()
            }
            .into(),
        )])
        .into(),
    );
    let session = session(&store, "s1");
    let cost = session.cost_total(&prices);
    assert!(within(cost, 3.0), "{cost:?}");
    let tally = tally_with_floor(session, &prices, at(0, 0));
    assert!(tally.models_seen.is_empty(), "{:?}", tally.models_seen);
    assert!(tally.reported_models.is_empty());
}

#[test]
fn a_model_priced_only_in_the_session_totals_is_seen_and_reported() {
    let mut store = OpenCodeStore::default();
    store.apply_session(row_with_totals(
        "s1",
        None,
        None,
        None,
        Some(at(10, 0)),
        Some(at(10, 1)),
        Some(totals(Some("mystery-1"), 6.5)),
    ));
    let session = session(&store, "s1");
    let prices = PriceTable::embedded();
    assert!(within(session.cost_total(&prices), 6.5));
    let tally = tally_with_floor(session, &prices, at(0, 0));
    assert_eq!(
        tally.models_seen,
        std::collections::BTreeSet::from(["mystery-1".to_string()])
    );
    assert_eq!(
        tally.reported_models,
        std::collections::BTreeSet::from(["mystery-1".to_string()])
    );
    assert!(
        tally.unpriced_models.is_empty(),
        "the model has no answer this week, so it must not be flagged unpriced"
    );
}

#[test]
fn an_unreported_totals_model_is_seen_but_not_reported() {
    let mut store = OpenCodeStore::default();
    store.apply_session(row_with_totals(
        "s1",
        None,
        None,
        None,
        Some(at(10, 0)),
        Some(at(10, 1)),
        Some(totals(Some("mystery-1"), 0.0)),
    ));
    let session = session(&store, "s1");
    let prices = PriceTable::embedded();
    assert!(within(session.cost_total(&prices), 0.0));
    let tally = tally_with_floor(session, &prices, at(0, 0));
    assert!(tally.models_seen.contains("mystery-1"));
    assert!(tally.reported_models.is_empty());
}

#[test]
fn the_parent_row_adds_the_opencode_prices_of_its_children() {
    let mut store = OpenCodeStore::default();
    store.apply_session(row_with_totals(
        "p1",
        None,
        None,
        None,
        Some(at(10, 0)),
        Some(at(10, 5)),
        Some(totals(Some("claude-opus-5-5"), 3.0)),
    ));
    store.apply_session(row_with_totals(
        "c1",
        Some("p1"),
        None,
        None,
        Some(at(10, 1)),
        Some(at(10, 4)),
        Some(totals(Some("claude-sonnet-5-5"), 2.0)),
    ));
    let cost = session(&store, "p1").cost_total(&PriceTable::embedded());
    assert!(within(cost, 5.0), "{cost:?}");
}

#[test]
fn a_parent_without_an_opencode_price_keeps_its_answers_next_to_a_priced_child() {
    let mut store = OpenCodeStore::default();
    store.apply_session(row(
        "p1",
        None,
        None,
        None,
        Some(at(10, 0)),
        Some(at(10, 5)),
    ));
    store.apply_answer(answer(
        "p1",
        "m1",
        "claude-opus-5-5",
        usage(1_000_000, 0),
        0.0,
    ));
    store.apply_session(row_with_totals(
        "c1",
        Some("p1"),
        None,
        None,
        Some(at(10, 1)),
        Some(at(10, 4)),
        Some(totals(Some("claude-sonnet-5-5"), 2.0)),
    ));
    let cost = session(&store, "p1").cost_total(&PriceTable::embedded());
    assert!(
        within(cost, 4.0),
        "the parent has no OpenCode price, so the row is the stored answers priced one by one: {cost:?}"
    );
}

#[test]
fn day_and_week_sums_stay_the_stored_answers_when_the_row_has_totals() {
    let mut store = OpenCodeStore::default();
    store.apply_answer(answer(
        "s1",
        "m1",
        "claude-opus-5-5",
        usage(1_000_000, 0),
        0.0,
    ));
    store.apply_session(row_with_totals(
        "s1",
        None,
        None,
        None,
        Some(at(10, 0)),
        Some(at(10, 5)),
        Some(totals(Some("claude-opus-5-5"), 80.0)),
    ));
    let session = session(&store, "s1");
    let prices = PriceTable::embedded();
    assert!(within(session.cost_total(&prices), 80.0));
    let day = session.cost_between(&prices, at(0, 0), at(23, 59));
    assert!(
        within(day, 4.0),
        "day and week sums must stay the per-answer rule of the stored week answers: {day:?}"
    );
}

#[test]
fn a_child_opencode_did_not_price_sends_the_whole_row_to_the_stored_answers() {
    let mut store = OpenCodeStore::default();
    store.apply_session(row_with_totals(
        "p1",
        None,
        None,
        None,
        Some(at(10, 0)),
        Some(at(10, 5)),
        Some(totals(Some("claude-opus-5-5"), 9.0)),
    ));
    store.apply_session(row_with_totals(
        "c1",
        Some("p1"),
        None,
        None,
        Some(at(10, 1)),
        Some(at(10, 4)),
        Some(totals(Some("claude-opus-5-5"), 0.0)),
    ));
    store.apply_answer(answer(
        "c1",
        "m1",
        "claude-opus-5-5",
        usage(1_000_000, 0),
        0.0,
    ));
    let cost = session(&store, "p1").cost_total(&PriceTable::embedded());
    assert!(
        within(cost, 4.0),
        "part of the session has no OpenCode price, so the row is the answers priced one by one: {cost:?}"
    );
}

#[test]
fn re_reading_a_child_row_replaces_its_totals() {
    let mut store = OpenCodeStore::default();
    store.apply_session(row_with_totals(
        "c1",
        Some("p1"),
        None,
        None,
        None,
        None,
        Some(totals(Some("gateway/m"), 1.0)),
    ));
    assert!(within(
        session(&store, "p1").cost_total(&PriceTable::embedded()),
        1.0
    ));
    store.apply_session(row_with_totals(
        "c1",
        Some("p1"),
        None,
        None,
        None,
        None,
        Some(totals(Some("gateway/m"), 2.0)),
    ));
    let cost = session(&store, "p1").cost_total(&PriceTable::embedded());
    assert!(within(cost, 2.0), "{cost:?}");
    assert_eq!(store.sessions().count(), 1);
}

#[test]
fn a_child_first_seen_top_level_carries_its_totals_into_the_parent() {
    let mut store = OpenCodeStore::default();
    store.apply_session(row_with_totals(
        "c1",
        None,
        None,
        None,
        Some(at(10, 0)),
        None,
        Some(totals(Some("gateway/m"), 1.0)),
    ));
    assert!(within(
        session(&store, "c1").cost_total(&PriceTable::embedded()),
        1.0
    ));
    store.apply_session(row_with_totals(
        "c1",
        Some("p1"),
        None,
        None,
        Some(at(10, 0)),
        None,
        Some(totals(Some("gateway/m"), 1.5)),
    ));
    assert_eq!(store.sessions().count(), 1);
    let cost = session(&store, "p1").cost_total(&PriceTable::embedded());
    assert!(within(cost, 1.5), "{cost:?}");
}
