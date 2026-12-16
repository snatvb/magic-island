use super::*;
use magic_island_domain::period::add_days;
use std::collections::BTreeMap;

fn ledger_with_days_before(until: NaiveDate) -> Ledger {
    let mut ledger = Ledger::new(BTreeMap::new(), Vec::new());
    let mut date = naive(2026, 11, 1);
    while date < until {
        let (start, end) = day_bounds(date, &tz(0));
        ledger.insert(date, LedgerDay::empty(start, end));
        date = add_days(date, 1);
    }
    ledger
}

#[test]
fn a_day_closes_exactly_when_the_grace_has_passed() {
    let ledger = ledger_with_days_before(naive(2026, 11, 29));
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
    let ledger = ledger_with_days_before(naive(2026, 11, 29));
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
        (0, utc("2026-12-02T12:00:00Z"), naive(2026, 10, 28)),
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

#[test]
fn sync_plan_defers_yesterday_capture_until_the_grace_passed() {
    let plan = ledger_sync_plan(
        utc("2026-11-30T00:01:00Z"),
        &tz(0),
        &Ledger::new(BTreeMap::new(), Vec::new()),
        utc("2026-11-23T00:00:00Z"),
        utc("2026-11-30T00:00:00Z"),
        &[],
        true,
    );
    assert!(!plan.capture_dates.contains(&naive(2026, 11, 29)));
    assert!(plan.capture_dates.contains(&naive(2026, 11, 28)));
    assert_eq!(plan.memory_forget, utc("2026-11-29T00:00:00Z"));
}

#[test]
fn sync_plan_forgets_to_the_seven_day_floor_once_yesterday_is_captured() {
    let plan = ledger_sync_plan(
        utc("2026-11-30T00:31:00Z"),
        &tz(0),
        &Ledger::new(BTreeMap::new(), Vec::new()),
        utc("2026-11-23T00:00:00Z"),
        utc("2026-11-24T00:00:00Z"),
        &[],
        true,
    );
    assert!(plan.capture_dates.contains(&naive(2026, 11, 29)));
    assert_eq!(plan.memory_forget, utc("2026-11-24T00:00:00Z"));
}

#[test]
fn sync_plan_backfills_from_the_first_day_the_memory_misses() {
    let plan = ledger_sync_plan(
        utc("2026-12-02T12:00:00Z"),
        &tz(0),
        &Ledger::new(BTreeMap::new(), Vec::new()),
        utc("2026-11-30T00:00:00Z"),
        utc("2026-11-30T00:00:00Z"),
        &[],
        true,
    );
    assert_eq!(plan.backfill_dates.first(), Some(&naive(2026, 11, 3)));
    assert_eq!(plan.backfill_dates.last(), Some(&naive(2026, 11, 29)));
    assert_eq!(plan.backfill_dates.len(), 27);
    assert_eq!(
        plan.capture_dates,
        vec![naive(2026, 11, 30), naive(2026, 12, 1)]
    );
}

#[test]
fn sync_plan_skips_backfill_when_the_memory_covers_the_window() {
    let plan = ledger_sync_plan(
        utc("2026-12-02T12:00:00Z"),
        &tz(0),
        &Ledger::new(BTreeMap::new(), Vec::new()),
        utc("2026-11-03T00:00:00Z"),
        utc("2026-11-30T00:00:00Z"),
        &[],
        true,
    );
    assert!(plan.backfill_dates.is_empty());
    assert!(!plan.capture_dates.is_empty());
}

#[test]
fn sync_plan_ignores_days_the_ledger_already_has() {
    let plan = ledger_sync_plan(
        utc("2026-12-02T12:00:00Z"),
        &tz(0),
        &ledger_with_days_before(naive(2026, 12, 2)),
        utc("2026-11-03T00:00:00Z"),
        utc("2026-11-30T00:00:00Z"),
        &[],
        true,
    );
    assert!(plan.capture_dates.is_empty());
    assert!(plan.backfill_dates.is_empty());
    assert_eq!(plan.memory_forget, utc("2026-11-30T00:00:00Z"));
}

#[test]
fn the_plan_does_not_backfill_sunday_on_monday_before_the_grace() {
    let floor = utc("2026-11-24T00:00:00Z");
    let plan = ledger_sync_plan(
        utc("2026-11-30T00:00:30Z"),
        &tz(0),
        &ledger_with_days_before(naive(2026, 11, 29)),
        floor,
        floor,
        &[],
        true,
    );
    assert_eq!(plan.capture_dates, Vec::<NaiveDate>::new());
    assert!(
        plan.backfill_dates.is_empty(),
        "Sunday ended 30 s ago and goes to a one-shot backfill without the grace"
    );
    assert_eq!(plan.memory_forget, utc("2026-11-24T00:00:00Z"));
}

#[test]
fn closed_days_of_the_seven_day_window_are_captured_as_the_brief_says() {
    let floor = utc("2026-11-26T00:00:00Z");
    let plan = ledger_sync_plan(
        utc("2026-12-02T12:00:00Z"),
        &tz(0),
        &ledger_with_days_before(naive(2026, 11, 26)),
        floor,
        floor,
        &[],
        true,
    );
    assert_eq!(
        plan.capture_dates,
        vec![
            naive(2026, 11, 26),
            naive(2026, 11, 27),
            naive(2026, 11, 28),
            naive(2026, 11, 29),
            naive(2026, 11, 30),
            naive(2026, 12, 1),
        ],
        "closed days of the seven-day window are captured once their grace has passed"
    );
}

#[test]
fn sync_plan_holds_a_closed_day_while_a_turn_started_before_the_day_ended() {
    let now = utc("2026-12-01T00:31:00Z");
    let floor = utc("2026-11-25T00:00:00Z");
    let ledger = ledger_with_days_before(naive(2026, 11, 30));
    let blocked = utc("2026-11-30T23:50:00Z");
    let plan = ledger_sync_plan(now, &tz(0), &ledger, floor, floor, &[blocked], true);
    assert!(plan.capture_dates.is_empty());
    assert!(
        plan.backfill_dates.is_empty(),
        "a day the memory holds must not go to the logs backfill while a turn runs"
    );
    assert_eq!(plan.memory_forget, utc("2026-11-25T00:00:00Z"));
    let after_end = utc("2026-12-01T00:10:00Z");
    let plan = ledger_sync_plan(now, &tz(0), &ledger, floor, floor, &[after_end], true);
    assert_eq!(plan.capture_dates, vec![naive(2026, 11, 30)]);
    assert_eq!(plan.memory_forget, floor);
}

#[test]
fn sync_plan_holds_closed_days_while_the_memory_is_not_whole() {
    let floor = utc("2026-11-25T00:00:00Z");
    let plan = ledger_sync_plan(
        utc("2026-12-01T00:31:00Z"),
        &tz(0),
        &ledger_with_days_before(naive(2026, 11, 30)),
        floor,
        floor,
        &[],
        false,
    );
    assert!(plan.capture_dates.is_empty());
    assert!(plan.backfill_dates.is_empty());
    assert_eq!(plan.memory_forget, utc("2026-11-25T00:00:00Z"));
}
