use super::*;

fn days_of(prices: &PriceTable, sessions: &[Session], expected_first: f64, expected_second: f64) {
    for (date, expected) in [
        (naive(2026, 11, 30), expected_first),
        (naive(2026, 12, 1), expected_second),
    ] {
        let (start, end) = day_bounds(date, &tz(0));
        let sessions_cost: f64 = sessions
            .iter()
            .map(|session| session.cost_between(prices, start, end))
            .sum();
        assert!(
            within(sessions_cost, expected),
            "day {date}: sessions {sessions_cost} vs {expected}"
        );
        let day = summarize_day(sessions.iter(), prices, start, end);
        let mut ledger = Ledger::new(prices.tiers(), Vec::new());
        ledger.insert(date, day);
        let cost = ledger.cost(prices, date, next_day(date));
        assert!(
            within(cost, sessions_cost),
            "day {date}: ledger {cost} vs sessions {sessions_cost}"
        );
    }
}

#[test]
fn ledger_cost_matches_the_session_costs_day_by_day() {
    let prices = PriceTable::embedded();
    let sessions = sessions();
    days_of(&prices, &sessions, 10.274_8, 0.076_09);
}

#[test]
fn ledger_cost_with_an_own_price_matches_the_session_costs() {
    let mut prices = PriceTable::embedded();
    let own = ModelPrice {
        input: 1.0,
        output: 2.0,
        ..ModelPrice::default()
    };
    prices.set_price_settings(BTreeMap::from([(QWEN.to_string(), own.into())]).into());
    days_of(&prices, &sessions(), 10.267_9, 0.026_39);
}

#[test]
fn model_and_provider_sums_add_up_to_the_ledger_cost() {
    let prices = PriceTable::embedded();
    let sessions = sessions();
    let ledger = ledger_for(&prices, &sessions);
    let (from, to) = (naive(2026, 11, 30), naive(2026, 12, 2));
    let total = ledger.cost(&prices, from, to);
    let by_model = ledger.costs_by_model(&prices, from, to);
    let by_provider = ledger.costs_by_provider(&prices, from, to);
    let model_sum: f64 = by_model.iter().map(|(_, usd)| usd).sum();
    let provider_sum: f64 = by_provider.iter().map(|(_, usd)| usd).sum();
    assert!(within(model_sum, total), "{model_sum} vs {total}");
    assert!(within(provider_sum, total), "{provider_sum} vs {total}");
    assert!(total > 0.0);
    let models: Vec<&str> = by_model.iter().map(|(model, _)| model.as_str()).collect();
    assert_eq!(models, vec![HAIKU, OPUS, SONNET, QWEN]);
    let providers: Vec<Provider> = by_provider.iter().map(|(provider, _)| *provider).collect();
    assert_eq!(providers, vec![Provider::Claude, Provider::OpenCode]);
}
