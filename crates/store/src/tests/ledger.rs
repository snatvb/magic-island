use super::*;

#[test]
fn a_garbage_ledger_file_is_replaced_by_a_fresh_one() {
    let dir = TempDir::new("ledger-garbage");
    let file = dir.write("days.json", "not json at all");
    let prices = PriceTable::embedded();
    let filters = vec!["p/**/*.jsonl".to_string()];
    assert!(load_ledger(&file, &prices, &filters).is_empty());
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
    assert_eq!(load_ledger(&kept, &prices, &filters).len(), 1);
    assert!(load_ledger(&foreign, &prices, &filters).is_empty());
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
        load_ledger(&old, &prices, &filters).is_empty(),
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
    let provisional =
        load_provisional_ledger(&old, &prices, &filters).expect("the old days are kept");
    assert_eq!(provisional.len(), 1);
    assert!(load_ledger(&old, &prices, &filters).is_empty());
    let current = dir.write(
        "current.json",
        &ledger_with_one_day(Ledger::new(prices.tiers(), filters.clone())).to_json(),
    );
    assert!(load_provisional_ledger(&current, &prices, &filters).is_none());
    let garbage = dir.write("garbage.json", "not json at all");
    assert!(load_provisional_ledger(&garbage, &prices, &filters).is_none());
}

fn ledger_with_one_day(mut ledger: Ledger) -> Ledger {
    use magic_island_domain::period::day_bounds;
    use magic_island_ledger::LedgerDay;
    let today = Utc::now().date_naive();
    let (start, end) = day_bounds(today, &Utc);
    ledger.insert(today, LedgerDay::empty(start, end));
    ledger
}
