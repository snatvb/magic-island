use crate::data::tests::*;
use crate::data::*;
use magic_island_agent_claude::ClaudeSpec;
use magic_island_domain::period::memory_floor;
use std::sync::atomic::Ordering;

fn zone_east(name: &str, memory_since: DateTime<Utc>) {
    let root = TempRoot::new(name);
    let east = chrono::FixedOffset::east_opt(3 * 3600).expect("valid offset");
    root.write(
        "p/a.jsonl",
        &format!(
            "{}\n{}",
            prompt("2026-11-30T05:00:00.000Z"),
            opus_line("2026-11-30T05:01:00.000Z", "msg_a", "end_turn")
        ),
        Some(epoch("2026-11-30T05:01:00Z")),
    );
    let (seconds, clock) = movable_clock(utc("2026-11-30T07:00:00Z"));
    let mut source = DataSource::new(PriceTable::embedded(), clock, east)
        .with_agent(Arc::new(ClaudeSpec::new(root.path.clone(), Vec::new())))
        .with_ledger(LedgerConfig {
            path: None,
            ledger: filled_ledger(
                &east,
                day_of("2026-11-01T00:00:00Z"),
                day_of("2026-11-30T00:00:00Z"),
                &[day_of("2026-11-29T00:00:00Z")],
            ),
            memory_since,
        });
    source.cold_scan().expect("the scan succeeds");
    source.run_ledger_backfill_sync();
    let stored_today = source
        .ledger
        .as_ref()
        .is_some_and(|ledger| ledger.contains_day(day_of("2026-11-30T00:00:00Z"), &east));

    let path = root.path.join("p/a.jsonl");
    append_line(&path, &prompt("2026-11-30T18:00:00.000Z"));
    append_line(
        &path,
        &opus_line("2026-11-30T18:01:00.000Z", "msg_b", "end_turn"),
    );
    source.read_changed(Provider::Claude, vec![path]);

    let later = utc("2026-12-07T07:00:00Z");
    seconds.store(later.timestamp(), Ordering::SeqCst);
    source.maintain_ledger();
    let expected = month_truth(&root.path, None, &east, later);
    assert!(within(expected, 8.0), "{expected}");
    let month = source.snapshot().month_usd;
    assert!(
        month.is_none_or(|usd| within(usd, expected)),
        "Monday was backfilled while still open (stored today: {stored_today}): month {month:?} vs truth {expected}"
    );
    assert!(month.is_some(), "the month stays unknown");
}

#[test]
fn a_zone_change_east_never_backfills_the_open_day() {
    zone_east("zone-east", utc("2026-11-30T00:00:00Z"));
}

#[test]
fn the_same_zone_all_along_keeps_monday_whole() {
    zone_east("zone-east-control", utc("2026-11-29T21:00:00Z"));
}

fn built_before(name: &str, built: &str) {
    let root = TempRoot::new(name);
    root.write(
        "p/w.jsonl",
        &format!(
            "{}\n{}",
            prompt("2026-11-25T10:00:00.000Z"),
            opus_line("2026-11-25T10:01:00.000Z", "msg_w", "end_turn")
        ),
        Some(epoch("2026-11-25T10:01:00Z")),
    );
    let built = utc(built);
    let (seconds, clock) = movable_clock(built);
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: None,
        ledger: filled_ledger(
            &Utc,
            day_of("2026-10-25T00:00:00Z"),
            day_of("2026-11-23T00:00:00Z"),
            &[],
        ),
        memory_since: memory_floor(built, &Utc),
    });
    let scanned = utc("2026-11-30T00:31:00Z");
    seconds.store(scanned.timestamp(), Ordering::SeqCst);
    source.cold_scan().expect("the scan succeeds");
    source.run_ledger_backfill_sync();
    source.maintain_ledger();

    let expected = month_truth(&root.path, None, &Utc, scanned);
    assert!(within(expected, 4.0), "{expected}");
    let month = source.snapshot().month_usd;
    assert!(
        month.is_none_or(|usd| within(usd, expected)),
        "last week was captured from a memory that starts this Monday: month {month:?} vs truth {expected}"
    );
    assert!(month.is_some(), "the month stays unknown");
}

#[test]
fn a_source_built_before_monday_and_scanned_after_keeps_last_week() {
    built_before("built-sunday", "2026-11-29T23:59:59Z");
}

#[test]
fn a_source_built_and_scanned_on_monday_keeps_last_week() {
    built_before("built-monday", "2026-11-30T00:31:00Z");
}

#[test]
fn a_sunday_answer_still_streaming_after_two_minutes_is_not_frozen() {
    streaming(
        "streaming",
        "2026-11-30T00:04:00.000Z",
        "2026-11-30T00:02:30Z",
    );
}

#[test]
fn a_sunday_answer_finished_inside_the_grace_is_whole() {
    streaming(
        "streaming-control",
        "2026-11-30T00:01:30.000Z",
        "2026-11-30T00:02:30Z",
    );
}

#[test]
fn a_cold_scan_after_monday_midnight_keeps_sunday_money() {
    let root = TempRoot::new("midnight-start");
    root.write(
        "p/sun.jsonl",
        &dated_session("2026-11-29", "msg_sun"),
        Some(epoch("2026-11-29T10:01:00Z")),
    );
    let sunday = day_of("2026-11-29T00:00:00Z");
    let built = utc("2026-11-29T23:59:59Z");
    let (seconds, clock) = movable_clock(built);
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: None,
        ledger: preseeded_ledger(utc("2026-11-30T00:31:00Z"), &[sunday]),
        memory_since: memory_floor(built, &Utc),
    });
    seconds.store(utc("2026-11-30T00:00:01Z").timestamp(), Ordering::SeqCst);
    source.cold_scan().expect("scan");
    seconds.store(utc("2026-11-30T00:31:00Z").timestamp(), Ordering::SeqCst);
    source.maintain_ledger();
    let month = source.snapshot().month_usd;
    assert!(
        month.is_some_and(|usd| within(usd, 4.0)),
        "Sunday was captured from a memory that never read it: month {month:?}"
    );
}
