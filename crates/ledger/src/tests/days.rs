use super::*;

#[test]
fn summarize_day_groups_answers_into_rows() {
    let prices = PriceTable::embedded();
    let sessions = sessions();
    let (start, end) = day_bounds(naive(2026, 11, 30), &tz(0));
    let day = summarize_day(sessions.iter(), &prices, start, end);
    assert_eq!(day.start, start);
    assert_eq!(day.end, end);
    let keys: Vec<(Provider, &str, Speed, bool)> = day
        .rows
        .iter()
        .map(|row| {
            (
                row.provider,
                row.model.as_str(),
                row.speed,
                row.long_context,
            )
        })
        .collect();
    assert_eq!(
        keys,
        vec![
            (Provider::Claude, HAIKU, Speed::Standard, true),
            (Provider::Claude, OPUS, Speed::Standard, false),
            (Provider::Claude, OPUS, Speed::Fast, false),
            (Provider::OpenCode, QWEN, Speed::Standard, false),
        ]
    );
    assert_eq!(day.rows[0].tokens, usage(120_000, 1_000));
    assert_eq!(day.rows[0].unreported, usage(120_000, 1_000));
    assert_eq!(day.rows[3].tokens, usage(3_000, 1_200));
    assert_eq!(day.rows[3].unreported, usage(2_000, 700));
    assert!(within(day.rows[3].reported_usd, 0.0123));
}

#[test]
fn missing_is_empty_when_every_day_is_present_with_matching_bounds() {
    let prices = PriceTable::embedded();
    let sessions = sessions();
    let ledger = ledger_for(&prices, &sessions);
    assert!(
        ledger
            .missing(naive(2026, 11, 30), naive(2026, 12, 2), &tz(0))
            .is_empty()
    );
}

#[test]
fn missing_lists_absent_days_and_days_with_other_bounds() {
    let prices = PriceTable::embedded();
    let sessions = sessions();
    let mut ledger = ledger_for(&prices, &sessions);
    ledger.days.remove(&naive(2026, 12, 1));
    assert_eq!(
        ledger.missing(naive(2026, 11, 30), naive(2026, 12, 2), &tz(0)),
        vec![naive(2026, 12, 1)]
    );
    assert_eq!(
        ledger.missing(naive(2026, 11, 30), naive(2026, 12, 2), &tz(3)),
        vec![naive(2026, 11, 30), naive(2026, 12, 1)]
    );
    let empty = Ledger::new(prices.tiers(), Vec::new());
    assert_eq!(
        empty.missing(naive(2026, 11, 28), naive(2026, 12, 1), &tz(0)),
        vec![
            naive(2026, 11, 28),
            naive(2026, 11, 29),
            naive(2026, 11, 30)
        ]
    );
}

#[test]
fn contains_day_and_stored_day_follow_the_zone_bounds_after_a_zone_move() {
    let prices = PriceTable::embedded();
    let sessions = sessions();
    let ledger = ledger_for(&prices, &sessions);
    let date = naive(2026, 11, 30);
    assert!(ledger.contains_day(date, &tz(0)));
    assert!(ledger.stored_day(date, &tz(0)).is_some());
    assert!(!ledger.contains_day(date, &tz(3)));
    assert!(ledger.stored_day(date, &tz(3)).is_none());
}

#[test]
fn prune_before_drops_the_older_days() {
    let mut ledger = json_ledger();
    ledger.insert(
        naive(2026, 11, 29),
        LedgerDay::empty(utc("2026-11-29T00:00:00Z"), utc("2026-11-30T00:00:00Z")),
    );
    ledger.prune_before(naive(2026, 11, 30));
    assert!(
        ledger
            .missing(naive(2026, 11, 30), naive(2026, 12, 2), &tz(0))
            .is_empty()
    );
    assert!(!ledger.days.contains_key(&naive(2026, 11, 29)));
    ledger.prune_before(naive(2026, 12, 1));
    assert_eq!(
        ledger.days.keys().copied().collect::<Vec<NaiveDate>>(),
        vec![naive(2026, 12, 1)]
    );
}

#[test]
fn drop_claude_absent_leaves_real_days_and_reports_whether_anything_left() {
    let mut ledger = json_ledger();
    assert!(!ledger.drop_absent(Provider::Claude));
    ledger.insert(naive(2026, 12, 2), absent_day());
    assert!(
        ledger
            .missing(naive(2026, 12, 2), naive(2026, 12, 3), &tz(0))
            .is_empty()
    );
    assert!(ledger.drop_absent(Provider::Claude));
    assert!(ledger.stored_day(naive(2026, 12, 2), &tz(0)).is_none());
    assert!(ledger.stored_day(naive(2026, 11, 30), &tz(0)).is_some());
    assert!(ledger.stored_day(naive(2026, 12, 1), &tz(0)).is_some());
}

#[test]
fn drop_absent_removes_only_days_absent_for_that_provider() {
    let mut ledger = json_ledger();
    ledger.insert(naive(2026, 12, 2), absent_day());
    assert!(!ledger.drop_absent(Provider::OpenCode));
    assert!(ledger.stored_day(naive(2026, 12, 2), &tz(0)).is_some());
    let (start, end) = day_bounds(naive(2026, 12, 3), &tz(0));
    ledger.insert(
        naive(2026, 12, 3),
        LedgerDay {
            absent: BTreeSet::from([Provider::Claude, Provider::OpenCode]),
            ..LedgerDay::empty(start, end)
        },
    );
    assert!(ledger.drop_absent(Provider::Claude));
    assert!(ledger.stored_day(naive(2026, 12, 2), &tz(0)).is_none());
    assert!(ledger.stored_day(naive(2026, 12, 3), &tz(0)).is_none());
    assert!(ledger.stored_day(naive(2026, 11, 30), &tz(0)).is_some());
}
