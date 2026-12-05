use crate::island::fixtures::{full_ledger, month_sessions, tz, utc};
use crate::island::month::*;
use crate::island::*;
use crate::ledger::LedgerDay;

fn naive(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).expect("valid date")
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
    assert!(
        !plan
            .capture_dates
            .contains(&utc("2026-11-29T00:00:00Z").date_naive())
    );
    assert!(
        plan.capture_dates
            .contains(&utc("2026-11-28T00:00:00Z").date_naive())
    );
    assert_eq!(plan.memory_forget, utc("2026-11-29T00:00:00Z"));
}

#[test]
fn sync_plan_forgets_to_the_week_start_once_yesterday_is_captured() {
    let plan = ledger_sync_plan(
        utc("2026-11-30T00:31:00Z"),
        &tz(0),
        &Ledger::new(BTreeMap::new(), Vec::new()),
        utc("2026-11-23T00:00:00Z"),
        utc("2026-11-30T00:00:00Z"),
        &[],
        true,
    );
    assert!(
        plan.capture_dates
            .contains(&utc("2026-11-29T00:00:00Z").date_naive())
    );
    assert_eq!(plan.memory_forget, utc("2026-11-30T00:00:00Z"));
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
    assert_eq!(
        plan.backfill_dates.first(),
        Some(&utc("2026-11-03T12:00:00Z").date_naive())
    );
    assert_eq!(
        plan.backfill_dates.last(),
        Some(&utc("2026-11-29T12:00:00Z").date_naive())
    );
    assert_eq!(plan.backfill_dates.len(), 27);
    assert_eq!(
        plan.capture_dates,
        vec![
            utc("2026-11-30T12:00:00Z").date_naive(),
            utc("2026-12-01T12:00:00Z").date_naive()
        ]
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
fn sync_plan_prunes_the_ledger_thirty_five_days_back() {
    let plan = ledger_sync_plan(
        utc("2026-12-02T12:00:00Z"),
        &tz(0),
        &Ledger::new(BTreeMap::new(), Vec::new()),
        utc("2026-11-30T00:00:00Z"),
        utc("2026-11-30T00:00:00Z"),
        &[],
        true,
    );
    assert_eq!(
        plan.ledger_prune_before,
        utc("2026-10-28T12:00:00Z").date_naive()
    );
}

#[test]
fn sync_plan_ignores_days_the_ledger_already_has() {
    let sessions = month_sessions();
    let plan = ledger_sync_plan(
        utc("2026-12-02T12:00:00Z"),
        &tz(0),
        &full_ledger(&sessions, "2026-12-02T12:00:00Z"),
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
fn the_plan_backfills_sunday_on_monday_before_the_grace() {
    let now = utc("2026-11-30T00:00:30Z");
    let week = week_start(now, &tz(0));
    let mut ledger = Ledger::new(PriceTable::embedded().tiers(), Vec::new());
    let mut date = naive(2026, 11, 1);
    while date < naive(2026, 11, 29) {
        let (start, end) = day_bounds(date, &tz(0));
        ledger.insert(
            date,
            LedgerDay {
                start,
                end,
                rows: Vec::new(),
                claude_absent: false,
            },
        );
        date = add_days(date, 1);
    }
    let plan = ledger_sync_plan(now, &tz(0), &ledger, week, week, &[], true);
    assert_eq!(plan.capture_dates, Vec::<NaiveDate>::new());
    assert!(
        plan.backfill_dates.is_empty(),
        "Sunday ended 30 s ago and goes to a one-shot backfill without the grace"
    );
    assert_eq!(plan.memory_forget, naive_midnight(2026, 11, 29));
}

#[test]
fn closed_days_of_this_week_are_captured_as_the_brief_says() {
    let now = utc("2026-12-02T12:00:00Z");
    let week = week_start(now, &tz(0));
    let mut ledger = Ledger::new(PriceTable::embedded().tiers(), Vec::new());
    let mut date = naive(2026, 11, 1);
    while date < naive(2026, 11, 30) {
        let (start, end) = day_bounds(date, &tz(0));
        ledger.insert(
            date,
            LedgerDay {
                start,
                end,
                rows: Vec::new(),
                claude_absent: false,
            },
        );
        date = add_days(date, 1);
    }
    let plan = ledger_sync_plan(now, &tz(0), &ledger, week, week, &[], true);
    assert_eq!(
        plan.capture_dates,
        vec![naive(2026, 11, 30), naive(2026, 12, 1)],
        "closed days of the current week stay out of the ledger until Monday"
    );
}

#[test]
fn sync_plan_holds_a_closed_day_while_a_turn_started_before_the_day_ended() {
    let now = utc("2026-12-01T00:31:00Z");
    let week = week_start(now, &tz(0));
    let mut ledger = Ledger::new(PriceTable::embedded().tiers(), Vec::new());
    let mut date = naive(2026, 11, 1);
    while date < naive(2026, 11, 30) {
        let (start, end) = day_bounds(date, &tz(0));
        ledger.insert(
            date,
            LedgerDay {
                start,
                end,
                rows: Vec::new(),
                claude_absent: false,
            },
        );
        date = add_days(date, 1);
    }
    let blocked = utc("2026-11-30T23:50:00Z");
    let plan = ledger_sync_plan(now, &tz(0), &ledger, week, week, &[blocked], true);
    assert!(plan.capture_dates.is_empty());
    assert!(
        plan.backfill_dates.is_empty(),
        "a day the memory holds must not go to the logs backfill while a turn runs"
    );
    assert_eq!(plan.memory_forget, naive_midnight(2026, 11, 30));
    let after_end = utc("2026-12-01T00:10:00Z");
    let plan = ledger_sync_plan(now, &tz(0), &ledger, week, week, &[after_end], true);
    assert_eq!(plan.capture_dates, vec![naive(2026, 11, 30)]);
    assert_eq!(plan.memory_forget, week);
}

#[test]
fn sync_plan_holds_closed_days_while_the_memory_is_not_whole() {
    let now = utc("2026-12-01T00:31:00Z");
    let week = week_start(now, &tz(0));
    let mut ledger = Ledger::new(PriceTable::embedded().tiers(), Vec::new());
    let mut date = naive(2026, 11, 1);
    while date < naive(2026, 11, 30) {
        let (start, end) = day_bounds(date, &tz(0));
        ledger.insert(
            date,
            LedgerDay {
                start,
                end,
                rows: Vec::new(),
                claude_absent: false,
            },
        );
        date = add_days(date, 1);
    }
    let plan = ledger_sync_plan(now, &tz(0), &ledger, week, week, &[], false);
    assert!(plan.capture_dates.is_empty());
    assert!(plan.backfill_dates.is_empty());
    assert_eq!(plan.memory_forget, naive_midnight(2026, 11, 30));
}

fn naive_midnight(year: i32, month: u32, day: u32) -> DateTime<Utc> {
    let (start, _) = day_bounds(naive(year, month, day), &tz(0));
    start
}
