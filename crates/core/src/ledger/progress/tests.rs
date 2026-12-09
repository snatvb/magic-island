use super::*;
use crate::island::ledger_sync_plan;
use crate::ledger::LedgerDay;
use crate::period::{Period, memory_floor};
use chrono::TimeDelta;
use std::collections::BTreeMap;

const NOW: &str = "2026-12-09T12:00:00Z";

fn utc(instant: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(instant)
        .expect("valid timestamp")
        .with_timezone(&Utc)
}

fn date(text: &str) -> NaiveDate {
    NaiveDate::parse_from_str(text, "%Y-%m-%d").expect("valid date")
}

fn dates_from(first: &str, count: i64) -> Vec<NaiveDate> {
    let first = date(first);
    (0..count)
        .map(|offset| first + TimeDelta::days(offset))
        .collect()
}

fn fresh_ledger() -> Ledger {
    Ledger::new(BTreeMap::new(), Vec::new())
}

fn store(ledger: &mut Ledger, day: NaiveDate) {
    let (start, end) = day_bounds(day, &Utc);
    ledger.insert(day, LedgerDay::empty(start, end));
}

fn progress(
    ledger: &Ledger,
    provisional: &[NaiveDate],
    period: Period,
    loading: bool,
) -> LedgerProgress {
    let now = utc(NOW);
    ledger_progress(
        LedgerFacts {
            ledger,
            provisional,
            memory_since: memory_floor(now, &Utc),
            loading,
        },
        period.window(now, &Utc),
        &Utc,
    )
}

#[test]
fn a_fresh_ledger_counts_the_old_month_days_as_pending_in_order() {
    let result = progress(&fresh_ledger(), &[], Period::Days30, true);
    assert_eq!(result.needed, 23);
    assert_eq!(result.stored, 0);
    assert_eq!(result.pending, dates_from("2026-11-10", 23));
    assert!(result.loading);
    assert!(!result.recounting);
}

#[test]
fn a_full_ledger_has_nothing_pending_or_loading() {
    let mut ledger = fresh_ledger();
    for day in dates_from("2026-11-10", 23) {
        store(&mut ledger, day);
    }
    let result = progress(&ledger, &[], Period::Days30, true);
    assert_eq!(result.needed, 23);
    assert_eq!(result.stored, 23);
    assert!(result.pending.is_empty());
    assert!(!result.loading);
}

#[test]
fn a_provisional_day_inside_the_period_marks_it_recounting() {
    let cases: [(Period, &[&str], bool); 4] = [
        (Period::Days30, &["2026-11-09"], false),
        (Period::Days30, &["2026-11-10"], true),
        (Period::Days30, &["2026-12-08"], true),
        (Period::Days7, &["2026-11-20"], false),
    ];
    for (period, provisional, expected) in cases {
        let days: Vec<NaiveDate> = provisional.iter().map(|text| date(text)).collect();
        let result = progress(&fresh_ledger(), &days, period, false);
        assert_eq!(
            result.recounting, expected,
            "{period:?} with {provisional:?}"
        );
    }
}

#[test]
fn short_windows_sit_inside_memory_and_need_nothing() {
    for period in [Period::Hours24, Period::Days7] {
        let result = progress(&fresh_ledger(), &[], period, true);
        assert_eq!(result.needed, 0, "{period:?}");
        assert!(result.pending.is_empty(), "{period:?}");
        assert!(!result.loading, "{period:?}");
    }
}

#[test]
fn a_day_is_needed_only_when_it_starts_before_memory() {
    let memory_since = utc("2026-12-03T00:00:00Z");
    let cases: [(&str, DateTime<Utc>, bool); 3] = [
        ("2026-12-02", memory_since, true),
        ("2026-12-03", memory_since, false),
        ("2026-12-03", utc("2026-12-03T00:00:01Z"), true),
    ];
    for (day, since, expected) in cases {
        assert_eq!(
            needs_backfill(date(day), since, &Utc),
            expected,
            "{day} vs {since}"
        );
    }
}

#[test]
fn pending_days_are_exactly_the_days_the_sync_plan_backfills() {
    let now = utc(NOW);
    let mut ledger = fresh_ledger();
    store(&mut ledger, date("2026-11-20"));
    store(&mut ledger, date("2026-11-25"));
    let memory_since = memory_floor(now, &Utc);
    let plan = ledger_sync_plan(now, &Utc, &ledger, memory_since, memory_since, &[], true);
    let result = progress(&ledger, &[], Period::Days30, false);
    assert_eq!(plan.backfill_dates, result.pending);
    assert_eq!(result.stored, 2);
}
