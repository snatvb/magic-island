use super::*;

#[test]
fn every_ledger_file_state_loads_to_the_expected_pair() {
    let dir = TempDir::new("ledger-states");
    let prices = PriceTable::embedded();
    let tiers = prices.tiers();
    let filters = vec!["p/**/*.jsonl".to_string()];
    let other_filters = vec!["other/**/*.jsonl".to_string()];
    let fresh = Ledger::new(tiers.clone(), filters.clone());
    let fitting = ledger_with_one_day(Ledger::new(tiers.clone(), filters.clone()));
    let foreign = ledger_with_one_day(Ledger::new(tiers.clone(), other_filters.clone()));
    let foreign_empty = Ledger::new(tiers.clone(), other_filters);
    let cases = [
        (
            "missing",
            dir.path.join("missing.json"),
            fresh.clone(),
            None,
        ),
        ("unreadable", dir.path.clone(), fresh.clone(), None),
        (
            "garbage",
            dir.write("garbage.json", "not json at all"),
            fresh.clone(),
            None,
        ),
        (
            "fits",
            dir.write("fits.json", &fitting.to_json()),
            fitting.clone(),
            None,
        ),
        (
            "foreign with days",
            dir.write("foreign.json", &foreign.to_json()),
            fresh.clone(),
            Some(foreign.clone()),
        ),
        (
            "foreign empty",
            dir.write("foreign-empty.json", &foreign_empty.to_json()),
            fresh.clone(),
            None,
        ),
    ];
    for (name, path, expected_ledger, expected_provisional) in cases {
        let loaded = load_ledgers(&path, &prices, &filters);
        assert_eq!(loaded.ledger, expected_ledger, "{name}: ledger");
        assert_eq!(
            loaded.provisional, expected_provisional,
            "{name}: provisional"
        );
    }
}

#[test]
fn a_garbage_ledger_file_is_replaced_by_a_fresh_one() {
    let dir = TempDir::new("ledger-garbage");
    let file = dir.write("days.json", "not json at all");
    let prices = PriceTable::embedded();
    let filters = vec!["p/**/*.jsonl".to_string()];
    assert!(load_ledgers(&file, &prices, &filters).ledger.is_empty());
}

#[test]
fn a_ledger_written_with_other_filters_is_rebuilt() {
    let dir = TempDir::new("ledger-filters");
    let prices = PriceTable::embedded();
    let kept = dir.write(
        "kept.json",
        &ledger_with_one_day(Ledger::new(
            prices.tiers(),
            vec!["p/**/*.jsonl".to_string()],
        ))
        .to_json(),
    );
    let foreign = dir.write(
        "foreign.json",
        &ledger_with_one_day(Ledger::new(
            prices.tiers(),
            vec!["other/**/*.jsonl".to_string()],
        ))
        .to_json(),
    );
    let filters = vec!["p/**/*.jsonl".to_string()];
    assert_eq!(load_ledgers(&kept, &prices, &filters).ledger.len(), 1);
    assert!(load_ledgers(&foreign, &prices, &filters).ledger.is_empty());
}

#[test]
fn a_ledger_written_under_the_old_filtered_meaning_is_rebuilt() {
    let dir = TempDir::new("ledger-old-meaning");
    let prices = PriceTable::embedded();
    let filters = vec!["p/**/*.jsonl".to_string()];
    let saved = ledger_with_one_day(Ledger::new(prices.tiers(), filters.clone()))
        .to_json()
        .replace(
            &format!("\"version\":{}", magic_island_ledger::LEDGER_VERSION),
            "\"version\":1",
        );
    let old = dir.write("old.json", &saved);
    assert!(
        load_ledgers(&old, &prices, &filters).ledger.is_empty(),
        "days written while filters dropped sessions must not be reused"
    );
}

#[test]
fn a_ledger_that_no_longer_fits_is_kept_as_provisional_days() {
    let dir = TempDir::new("ledger-provisional");
    let prices = PriceTable::embedded();
    let filters = vec!["p/**/*.jsonl".to_string()];
    let saved = ledger_with_one_day(Ledger::new(prices.tiers(), filters.clone()))
        .to_json()
        .replace(
            &format!("\"version\":{}", magic_island_ledger::LEDGER_VERSION),
            "\"version\":0",
        );
    let old = dir.write("old.json", &saved);
    let provisional = load_ledgers(&old, &prices, &filters)
        .provisional
        .expect("the old days are kept");
    assert_eq!(provisional.len(), 1);
    assert!(load_ledgers(&old, &prices, &filters).ledger.is_empty());
    let current = dir.write(
        "current.json",
        &ledger_with_one_day(Ledger::new(prices.tiers(), filters.clone())).to_json(),
    );
    assert!(
        load_ledgers(&current, &prices, &filters)
            .provisional
            .is_none()
    );
    let garbage = dir.write("garbage.json", "not json at all");
    assert!(
        load_ledgers(&garbage, &prices, &filters)
            .provisional
            .is_none()
    );
}

fn ledger_with_one_day(mut ledger: Ledger) -> Ledger {
    use magic_island_domain::period::day_bounds;
    use magic_island_ledger::LedgerDay;
    let today = Utc::now().date_naive();
    let (start, end) = day_bounds(today, &Utc);
    ledger.insert(today, LedgerDay::empty(start, end));
    ledger
}
