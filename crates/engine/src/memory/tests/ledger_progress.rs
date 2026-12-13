use super::*;
use crate::backfill::{BackfillMessage, BackfillOutcome};
use magic_island_domain::period::day_bounds;
use magic_island_domain::period::memory_floor;
use magic_island_ledger::LedgerDay;

fn land(source: &mut DataSource<Utc>, date: NaiveDate) {
    let (start, end) = day_bounds(date, &Utc);
    let generation = source.backfill_generation;
    source.receive_backfill(
        BackfillMessage::Day {
            generation,
            date,
            day: LedgerDay::empty(start, end),
        },
        Instant::now(),
    );
}

#[test]
fn a_running_backfill_reports_its_progress_until_the_last_day_lands() {
    let root = TempRoot::new("ledger-progress");
    let now = utc("2026-12-09T12:00:00Z");
    let (_, clock) = movable_clock(now);
    let skipped = [
        day_of("2026-11-20T00:00:00Z"),
        day_of("2026-11-25T00:00:00Z"),
    ];
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: None,
        ledger: preseeded_ledger(now, &skipped),
        memory_since: memory_floor(now, &Utc),
    });
    source.cold_scan().expect("the scan succeeds");
    source.backfill_running = true;
    let [first, last] = skipped;

    let started = source.usage_report(UsagePeriod::Days30);
    assert_eq!(started.ledger.needed, 23);
    assert_eq!(started.ledger.stored, 21);
    assert_eq!(started.ledger.pending, skipped.to_vec());
    assert!(started.ledger.loading);
    assert!(!started.complete);

    land(&mut source, first);
    let partly = source.usage_report(UsagePeriod::Days30);
    assert_eq!(partly.ledger.stored, 22);
    assert_eq!(partly.ledger.pending, vec![last]);
    assert!(partly.ledger.loading);

    land(&mut source, last);
    let generation = source.backfill_generation;
    source.receive_backfill(
        BackfillMessage::Done {
            generation,
            outcome: BackfillOutcome::Finished,
        },
        Instant::now(),
    );
    let done = source.usage_report(UsagePeriod::Days30);
    assert_eq!(done.ledger.stored, 23);
    assert!(done.ledger.pending.is_empty());
    assert!(!done.ledger.loading);
    assert!(done.complete);
}
