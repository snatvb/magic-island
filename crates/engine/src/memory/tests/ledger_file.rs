use super::*;
use crate::backfill::collect_backfill_days;
use crate::tests::claude_specs;
use magic_island_domain::period::memory_floor;
use std::fs;
use std::sync::atomic::Ordering;

#[test]
fn the_backfill_thread_fills_the_month_and_writes_the_ledger_file() {
    let root = TempRoot::new("backfill-month");
    root.write(
        "p/far.jsonl",
        &dated_session("2026-11-22", "msg_far"),
        Some(epoch("2026-11-22T10:01:00Z")),
    );
    root.write(
        "p/near.jsonl",
        &dated_session("2026-11-29", "msg_near"),
        Some(epoch("2026-11-29T10:01:00Z")),
    );
    let ledger_path = ledger_file(&root, "backfill");
    let now = utc("2026-12-02T12:00:00Z");
    let (_, clock) = movable_clock(now);
    let missing_days = [
        utc("2026-11-22T00:00:00Z").date_naive(),
        utc("2026-11-29T00:00:00Z").date_naive(),
    ];
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: Some(ledger_path.clone()),
        ledger: preseeded_ledger(now, &missing_days),
        memory_since: memory_floor(now, &Utc),
    });
    source.cold_scan().expect("the scan succeeds");
    let timings = LoopTimings {
        between_snapshots: Duration::ZERO,
        batch: Duration::from_millis(20),
        idle_rebuild: Duration::from_millis(50),
        ..LoopTimings::default()
    };
    let (events, snapshots, handle, time) = spawn_loop(source, timings);

    let month = next_matching_snapshot(&snapshots, &time, BACKFILL_POLL, |snapshot| {
        snapshot.month_usd.is_some_and(|usd| usd > 0.0)
    });
    assert!(
        within(month.month_usd.unwrap(), 8.0),
        "{:?}",
        month.month_usd
    );
    assert_eq!(
        month
            .month_models
            .iter()
            .map(|share| share.label.as_str())
            .collect::<Vec<_>>(),
        ["opus"]
    );
    assert!(within(month.month_models[0].usd, 8.0));
    assert_eq!(
        month
            .month_agents
            .iter()
            .map(|share| share.label.as_str())
            .collect::<Vec<_>>(),
        ["Claude"]
    );

    let written = fs::read_to_string(&ledger_path).expect("the ledger file was written");
    let reloaded = Ledger::from_json(&written).expect("the file parses");
    let far = utc("2026-11-22T00:00:00Z").date_naive();
    assert!(reloaded.contains_day(far, &Utc));
    assert!(within(
        reloaded.cost(
            &PriceTable::embedded(),
            far,
            far.succ_opt().expect("the next day")
        ),
        4.0
    ));
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn a_second_source_shows_the_month_from_the_written_ledger_file() {
    let root = TempRoot::new("reloaded-month");
    root.write(
        "p/far.jsonl",
        &dated_session("2026-11-22", "msg_far"),
        Some(epoch("2026-11-22T10:01:00Z")),
    );
    let ledger_path = ledger_file(&root, "reloaded");
    let now = utc("2026-12-02T12:00:00Z");
    let (_, clock) = movable_clock(now);
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: Some(ledger_path.clone()),
        ledger: preseeded_ledger(now, &[utc("2026-11-22T00:00:00Z").date_naive()]),
        memory_since: memory_floor(now, &Utc),
    });
    source.cold_scan().expect("the scan succeeds");
    source.run_ledger_backfill_sync();
    assert!(within(source.snapshot().month_usd.unwrap(), 4.0));

    let written = fs::read_to_string(&ledger_path).expect("the ledger file was written");
    let (_, clock) = movable_clock(now);
    let mut reloaded = root.source(clock).with_ledger(LedgerConfig {
        path: None,
        ledger: Ledger::from_json(&written).expect("the file parses"),
        memory_since: memory_floor(now, &Utc),
    });
    reloaded.cold_scan().expect("the scan succeeds");
    assert!(within(reloaded.snapshot().month_usd.unwrap(), 4.0));
}

#[test]
fn backfill_days_never_overwrite_a_day_the_ledger_already_has() {
    let root = TempRoot::new("no-overwrite");
    root.write(
        "p/far.jsonl",
        &dated_session("2026-11-22", "msg_far"),
        Some(epoch("2026-11-22T10:01:00Z")),
    );
    let now = utc("2026-12-02T12:00:00Z");
    let day = utc("2026-11-22T00:00:00Z").date_naive();
    let full = collect_backfill_days(
        &claude_specs(&root.path),
        &PriceTable::embedded(),
        &Utc,
        &[day],
    );
    assert_eq!(
        full[0]
            .1
            .rows
            .iter()
            .map(|row| row.tokens.input)
            .sum::<u64>(),
        1_000_000,
        "the backfill reader must find the fixture session"
    );

    let (_, clock) = movable_clock(now);
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: None,
        ledger: preseeded_ledger(now, &[]),
        memory_since: memory_floor(now, &Utc),
    });
    source.cold_scan().expect("the scan succeeds");
    assert!(
        !source.remember_ledger_days(full),
        "the empty day must survive"
    );
    assert!(within(source.snapshot().month_usd.unwrap(), 0.0));
}

#[test]
fn the_monday_rollover_keeps_sunday_money_in_the_month() {
    let root = TempRoot::new("rollover");
    root.write(
        "p/sun.jsonl",
        &dated_session("2026-11-29", "msg_sun"),
        Some(epoch("2026-11-29T23:59:00Z")),
    );
    let ledger_path = ledger_file(&root, "rollover");
    let evening = utc("2026-11-29T23:59:30Z");
    let (seconds, clock) = movable_clock(evening);
    let sunday = utc("2026-11-29T00:00:00Z").date_naive();
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: Some(ledger_path.clone()),
        ledger: preseeded_ledger(utc("2026-11-30T00:03:00Z"), &[sunday]),
        memory_since: memory_floor(evening, &Utc),
    });
    source
        .cold_scan()
        .expect("the fresh file is inside the week");

    seconds.store(utc("2026-11-30T00:01:00Z").timestamp(), Ordering::SeqCst);
    source.maintain_ledger();
    let early = source.snapshot();
    assert!(
        within(early.month_usd.expect("memory still holds Sunday"), 4.0),
        "Sunday is inside the grace period and memory has not been forgotten: {:?}",
        early.month_usd
    );

    seconds.store(utc("2026-11-30T00:31:00Z").timestamp(), Ordering::SeqCst);
    source.maintain_ledger();
    let snapshot = source.snapshot();
    assert!(
        within(snapshot.month_usd.unwrap(), 4.0),
        "{:?}",
        snapshot.month_usd
    );
    let written = fs::read_to_string(&ledger_path).expect("the ledger file was written");
    assert!(
        Ledger::from_json(&written)
            .expect("the file parses")
            .contains_day(sunday, &Utc)
    );
}

#[test]
fn a_source_without_a_ledger_keeps_the_month_unknown() {
    let root = TempRoot::new("no-ledger");
    let (_, clock) = movable_clock(utc("2026-12-02T12:00:00Z"));
    let source = root.source(clock);
    assert_eq!(source.snapshot().month_usd, None);
}

const VERSION_2_LEDGER: &str = r#"{"version":2,"tiers":{},"filters":[],"days":{"2026-11-30":{"start":"2026-11-30T00:00:00Z","end":"2026-12-01T00:00:00Z","rows":[{"provider":"claude","model":"claude-opus-5-5","speed":"standard","long_context":false,"tokens":{"input":1,"output":0,"cache_read":0,"cache_write_5m":0,"cache_write_1h":0},"unreported":{"input":1,"output":0,"cache_read":0,"cache_write_5m":0,"cache_write_1h":0},"reported_usd":0.0}]}}}"#;

#[test]
fn a_ledger_saved_by_version_2_is_rebuilt_from_its_first_day() {
    let root = TempRoot::new("ledger-version-2");
    root.write("old-days.json", VERSION_2_LEDGER, None);
    let prices = magic_island_pricing::PriceTable::embedded();
    let path = ledger_file(&root, "old");
    let ledger = magic_island_store::load_ledgers(&path, &prices, &[]).ledger;
    assert_eq!(
        ledger.missing(
            day_of("2026-11-30T00:00:00Z"),
            day_of("2026-12-01T00:00:00Z"),
            &Utc
        ),
        vec![day_of("2026-11-30T00:00:00Z")]
    );
    assert!(
        magic_island_store::load_ledgers(&path, &prices, &[])
            .provisional
            .is_none()
    );
}
