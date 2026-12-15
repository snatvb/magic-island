use super::*;
use magic_island_domain::period::add_days;
use std::collections::BTreeMap;

fn ledger_before_nov_29() -> Ledger {
    let mut ledger = Ledger::new(BTreeMap::new(), Vec::new());
    let mut date = naive(2026, 11, 1);
    while date < naive(2026, 11, 29) {
        let (start, end) = day_bounds(date, &tz(0));
        ledger.insert(date, LedgerDay::empty(start, end));
        date = add_days(date, 1);
    }
    ledger
}

#[test]
fn a_day_closes_exactly_when_the_grace_has_passed() {
    let ledger = ledger_before_nov_29();
    let rows = [
        (utc("2026-11-30T00:29:59Z"), Vec::new()),
        (utc("2026-11-30T00:30:00Z"), vec![naive(2026, 11, 29)]),
        (utc("2026-11-30T00:30:01Z"), vec![naive(2026, 11, 29)]),
    ];
    for (now, expected) in rows {
        let plan = ledger_sync_plan(
            now,
            &tz(0),
            &ledger,
            utc("2026-11-01T00:00:00Z"),
            utc("2026-11-01T00:00:00Z"),
            &[],
            true,
        );
        assert_eq!(plan.capture_dates, expected, "now {now}");
    }
}

#[test]
fn a_turn_started_at_the_day_end_does_not_hold_the_day_open() {
    let ledger = ledger_before_nov_29();
    let now = utc("2026-11-30T01:00:00Z");
    let rows = [
        (utc("2026-11-29T23:59:59Z"), Vec::new()),
        (utc("2026-11-30T00:00:00Z"), vec![naive(2026, 11, 29)]),
    ];
    for (started, expected) in rows {
        let plan = ledger_sync_plan(
            now,
            &tz(0),
            &ledger,
            utc("2026-11-01T00:00:00Z"),
            utc("2026-11-01T00:00:00Z"),
            &[started],
            true,
        );
        assert_eq!(plan.capture_dates, expected, "turn started {started}");
    }
}

#[test]
fn the_ledger_prune_point_counts_today_in_the_zone() {
    let rows = [
        (3, utc("2026-11-30T22:00:00Z"), naive(2026, 10, 27)),
        (-5, utc("2026-12-01T02:00:00Z"), naive(2026, 10, 26)),
    ];
    for (hours, now, expected) in rows {
        let plan = ledger_sync_plan(
            now,
            &tz(hours),
            &Ledger::new(BTreeMap::new(), Vec::new()),
            utc("2026-11-01T00:00:00Z"),
            utc("2026-11-01T00:00:00Z"),
            &[],
            true,
        );
        assert_eq!(plan.ledger_prune_before, expected, "zone {hours:+}");
    }
}
