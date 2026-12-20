use super::*;
use magic_island_pricing::PriceTable;
use std::collections::BTreeSet;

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
        tally_with_floor(&session, &prices, at(0, 0, 0)).unpriced_models,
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
fn window_tally_groups_the_window_money_by_model() {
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
    let window = PeriodWindow {
        start: at(10, 0, 0),
        end: at(12, 0, 0),
    };
    let by_model = session
        .window_tally(
            &prices,
            TallyWindows {
                today: window,
                week: window,
            },
            CacheReads::default(),
        )
        .today_labels;
    assert_eq!(by_model.len(), 2, "{by_model:?}");
    assert_eq!(by_model[0].label, "opus");
    assert!(within(by_model[0].spend.usd, 4.0), "{:?}", by_model[0]);
    assert_eq!(by_model[1].label, "sonnet");
    assert!(within(by_model[1].spend.usd, 2.0), "{:?}", by_model[1]);
}
