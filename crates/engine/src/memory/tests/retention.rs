use super::*;
use crate::tests::{TempRoot, movable_clock, utc};
use chrono::NaiveDate;
use magic_island_domain::period::{day_bounds, memory_floor};
use magic_island_ledger::{Ledger, LedgerDay};
use magic_island_pricing::PriceTable;

const NOW: &str = "2026-12-02T12:00:00Z";
const RETENTION_ROWS: [(&str, bool); 2] = [("2026-10-28", true), ("2026-10-27", false)];

fn day(text: &str) -> NaiveDate {
    text.parse().expect("a test date parses")
}

fn ledger_with(days: &[&str]) -> Ledger {
    let mut ledger = Ledger::new(PriceTable::embedded().tiers(), Vec::new());
    for text in days {
        let date = day(text);
        let (start, end) = day_bounds(date, &Utc);
        ledger.insert(date, LedgerDay::empty(start, end));
    }
    ledger
}

fn source_with(root: &TempRoot, ledger: Ledger, memory_since: DateTime<Utc>) -> DataSource<Utc> {
    let (_, clock) = movable_clock(utc(NOW));
    root.source(clock).with_ledger(LedgerConfig {
        path: None,
        ledger,
        memory_since,
    })
}

fn keeps(source: &DataSource<Utc>, text: &str) -> bool {
    source
        .ledger
        .as_ref()
        .is_some_and(|ledger| ledger.contains_day(day(text), &Utc))
}

#[test]
fn maintenance_prunes_ledger_days_past_the_retention_window() {
    let root = TempRoot::new("retention-maintenance");
    let dates = RETENTION_ROWS.map(|(date, _)| date);
    let mut source = source_with(&root, ledger_with(&dates), memory_floor(utc(NOW), &Utc));
    source.maintain_ledger();
    for (date, kept) in RETENTION_ROWS {
        assert_eq!(keeps(&source, date), kept, "{date}");
    }
}

#[test]
fn a_newly_remembered_day_prunes_ledger_days_past_the_retention_window() {
    let root = TempRoot::new("retention-remember");
    let dates = RETENTION_ROWS.map(|(date, _)| date);
    let mut source = source_with(&root, ledger_with(&dates), memory_floor(utc(NOW), &Utc));
    let (start, end) = day_bounds(day("2026-12-01"), &Utc);
    assert!(source.remember_ledger_days(vec![(day("2026-12-01"), LedgerDay::empty(start, end))]));
    for (date, kept) in RETENTION_ROWS {
        assert_eq!(keeps(&source, date), kept, "{date}");
    }
}

#[test]
fn maintenance_moves_memory_since_up_to_the_window_floor() {
    let root = TempRoot::new("retention-memory-since");
    let mut source = source_with(
        &root,
        ledger_with(&["2026-11-25"]),
        utc("2026-11-25T00:00:00Z"),
    );
    source.maintain_ledger();
    assert_eq!(source.memory_since, Some(utc("2026-11-26T00:00:00Z")));
}
