use crate::data::backfill::collect_backfill_days;
use crate::data::tests::*;
use crate::data::watch::Watches;
use crate::data::*;
use chrono::TimeDelta;
use magic_island_core::ledger::day_bounds;
use magic_island_core::period::memory_floor;
#[cfg(windows)]
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::mpsc;

#[test]
fn a_logs_root_missing_during_the_backfill_stores_zero_days() {
    let root = TempRoot::missing("root-missing");
    let days = collect_backfill_days(
        &claude_specs(&root.path),
        &PriceTable::embedded(),
        &Utc,
        utc("2026-11-22T00:00:00Z"),
        &[far_day()],
    );
    assert_eq!(
        days.len(),
        1,
        "a missing logs folder means no Claude: the backfill must still store the day as zero"
    );
    assert!(days[0].1.rows.is_empty(), "{:?}", days[0].1.rows);
    assert!(
        days[0].1.is_absent(Provider::Claude),
        "a zero day written while the folder was away must be marked, \
             so it is recaptured when the folder appears"
    );
}

#[cfg(windows)]
#[test]
fn an_unreadable_logs_root_during_the_backfill_stores_no_complete_days() {
    let root = TempRoot::new("root-denied-backfill");
    let _denied = DeniedFolder::new(&root.path);
    let days = collect_backfill_days(
        &claude_specs(&root.path),
        &PriceTable::embedded(),
        &Utc,
        utc("2026-11-22T00:00:00Z"),
        &[far_day()],
    );
    assert!(
        days.is_empty(),
        "an unreadable logs folder still produced {} empty day(s) for the ledger",
        days.len()
    );
}

fn folder_present(name: &str) -> (Option<f64>, f64, f64) {
    let root = TempRoot::new(name);
    root.write(
        "p/mon.jsonl",
        &format!(
            "{}\n{}",
            prompt("2026-11-30T10:00:00.000Z"),
            opus_line("2026-11-30T10:01:00.000Z", "msg_mon", "end_turn")
        ),
        Some(epoch("2026-11-30T10:01:00Z")),
    );
    let start = utc("2026-12-02T09:00:00Z");
    let (seconds, clock) = movable_clock(start);
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: None,
        ledger: filled_ledger(
            &Utc,
            day_of("2026-10-25T00:00:00Z"),
            day_of("2026-11-30T00:00:00Z"),
            &[],
        ),
        memory_since: memory_floor(start - TimeDelta::minutes(30), &Utc),
    });
    source.cold_scan().expect("the folder reads");
    source.maintain_ledger();
    let now = utc("2026-12-02T10:00:00Z");
    seconds.store(now.timestamp(), Ordering::SeqCst);
    source.maintain_ledger();
    let snapshot = source.snapshot();
    (
        snapshot.month_usd,
        snapshot.week_usd,
        month_truth(&root.path, None, &Utc, now),
    )
}

#[test]
fn a_logs_folder_present_from_the_start_captures_this_week() {
    let (month, week, truth) = folder_present("root-present");
    assert!(
        month.is_some_and(|usd| within(usd, truth)),
        "the week was not captured from a whole memory: {month:?}, week {week}, truth {truth}"
    );
}

fn monday_log(root: &TempRoot) {
    root.write(
        "p/mon.jsonl",
        &format!(
            "{}\n{}",
            prompt("2026-11-30T10:00:00.000Z"),
            opus_line("2026-11-30T10:01:00.000Z", "msg_mon", "end_turn")
        ),
        Some(epoch("2026-11-30T10:01:00Z")),
    );
}

fn old_log(root: &TempRoot) {
    root.write(
        "p/old.jsonl",
        &format!(
            "{}\n{}",
            prompt("2026-11-20T10:00:00.000Z"),
            opus_line("2026-11-20T10:01:00.000Z", "msg_old", "end_turn")
        ),
        Some(epoch("2026-11-20T10:01:00Z")),
    );
}

#[test]
fn a_backfill_computed_while_the_folder_was_away_is_not_stored_as_absent_after_it_lands() {
    let root = TempRoot::missing("k10-late-backfill");
    let start = utc("2026-12-02T12:00:00Z");
    let (_seconds, clock) = movable_clock(start);
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: None,
        ledger: Ledger::new(PriceTable::embedded().tiers(), Vec::new()),
        memory_since: memory_floor(start, &Utc),
    });
    let (sender, _receiver) = mpsc::channel();
    let mut watch = Watches::new(source.watch_specs(), sender);
    source
        .cold_scan()
        .expect("a missing folder reads as no Claude, not as an error");
    let dates = source
        .sync_plan(start)
        .expect("a ledger plan")
        .backfill_dates;
    let since = day_bounds(dates[0], &Utc).0;
    let in_flight = collect_backfill_days(
        &claude_specs(&root.path),
        &PriceTable::embedded(),
        &Utc,
        since,
        &dates,
    );
    assert!(
        in_flight
            .iter()
            .all(|(_, day)| day.is_absent(Provider::Claude)),
        "the fixture must start with the folder away"
    );
    old_log(&root);
    watch.refresh(&mut source);
    source.finish_ledger_backfill(in_flight);
    source.maintain_ledger();
    let after = source.snapshot().month_usd;
    let truth = month_truth(&root.path, None, &Utc, start);
    for date in &dates {
        let stored = source
            .ledger
            .as_ref()
            .and_then(|ledger| ledger.stored_day(*date, &Utc));
        assert!(
            stored.is_none_or(|day| !day.is_absent(Provider::Claude)),
            "{date} stayed marked absent in the ledger although the folder was back"
        );
    }
    assert!(
        after.is_none_or(|usd| within(usd, truth)),
        "the in-flight backfill claimed a wrong month after the folder appeared: \
             {after:?} vs {truth}"
    );
    source.cold_scan().expect("the folder is there now");
    source.run_ledger_backfill_sync();
    source.maintain_ledger();
    let after_restart = source.snapshot().month_usd;
    drop(watch);
    assert!(
        after_restart.is_some_and(|usd| within(usd, truth)),
        "the month was not rebuilt from the folder after one more cold scan: \
             {after_restart:?} vs {truth}"
    );
}

#[test]
fn a_logs_folder_that_appears_after_this_weeks_days_were_captured_is_not_left_at_zero() {
    let root = TempRoot::missing("k9-late-folder");
    let start = utc("2026-12-02T09:00:00Z");
    let (seconds, clock) = movable_clock(start);
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: None,
        ledger: filled_ledger(
            &Utc,
            day_of("2026-10-25T00:00:00Z"),
            day_of("2026-11-30T00:00:00Z"),
            &[],
        ),
        memory_since: memory_floor(start, &Utc),
    });
    let (sender, _receiver) = mpsc::channel();
    let mut watch = Watches::new(source.watch_specs(), sender);
    source
        .cold_scan()
        .expect("a missing folder reads as no Claude, not as an error");
    source.maintain_ledger();
    let monday = day_of("2026-11-30T00:00:00Z");
    assert!(
        source
            .ledger
            .as_ref()
            .is_some_and(|ledger| ledger.contains_day(monday, &Utc)),
        "Monday was not stored as zero while the folder was away"
    );
    monday_log(&root);
    watch.refresh(&mut source);
    let now = utc("2026-12-02T10:00:00Z");
    seconds.store(now.timestamp(), Ordering::SeqCst);
    source.maintain_ledger();
    let snapshot = source.snapshot();
    drop(watch);
    let truth = month_truth(&root.path, None, &Utc, now);
    assert!(
        snapshot.month_usd.is_some_and(|usd| within(usd, truth)),
        "days captured while the folder was away stayed at zero after it appeared: \
             30 days {:?}, week {}, truth {truth}",
        snapshot.month_usd,
        snapshot.week_usd
    );
}

#[test]
fn a_logs_folder_that_appears_after_the_backfill_ran_is_not_left_at_zero() {
    let root = TempRoot::missing("k9-late-folder-backfill");
    let start = utc("2026-12-02T12:00:00Z");
    let (seconds, clock) = movable_clock(start);
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: None,
        ledger: Ledger::new(PriceTable::embedded().tiers(), Vec::new()),
        memory_since: memory_floor(start, &Utc),
    });
    let (sender, _receiver) = mpsc::channel();
    let mut watch = Watches::new(source.watch_specs(), sender);
    source
        .cold_scan()
        .expect("a missing folder reads as no Claude, not as an error");
    source.run_ledger_backfill_sync();
    source.maintain_ledger();
    let old_day = day_of("2026-11-20T00:00:00Z");
    assert!(
        source
            .ledger
            .as_ref()
            .is_some_and(|ledger| ledger.contains_day(old_day, &Utc)),
        "the backfill did not store Nov 20 as zero while the folder was away"
    );
    old_log(&root);
    watch.refresh(&mut source);
    let now = utc("2026-12-03T12:00:00Z");
    seconds.store(now.timestamp(), Ordering::SeqCst);
    source.run_ledger_backfill_sync();
    source.maintain_ledger();
    let snapshot = source.snapshot();
    drop(watch);
    let truth = month_truth(&root.path, None, &Utc, now);
    assert!(
        snapshot.month_usd.is_some_and(|usd| within(usd, truth)),
        "days backfilled while the folder was away stayed at zero after it appeared: \
             30 days {:?}, truth {truth}",
        snapshot.month_usd
    );
}

#[cfg(windows)]
struct DeniedFolder {
    path: PathBuf,
}

#[cfg(windows)]
impl DeniedFolder {
    fn new(path: &Path) -> DeniedFolder {
        run_icacls(path, &["/deny", "*S-1-1-0:(OI)(CI)(RX)"]);
        DeniedFolder {
            path: path.to_path_buf(),
        }
    }
}

#[cfg(windows)]
impl Drop for DeniedFolder {
    fn drop(&mut self) {
        run_icacls(&self.path, &["/remove:d", "*S-1-1-0"]);
    }
}

#[cfg(windows)]
fn run_icacls(path: &Path, args: &[&str]) {
    let output = std::process::Command::new("icacls")
        .arg(path)
        .args(args)
        .output()
        .expect("icacls runs");
    assert!(
        output.status.success(),
        "icacls {}: {}",
        path.display(),
        String::from_utf8_lossy(&output.stdout)
    );
}

#[cfg(windows)]
fn folder_denied_at_start(name: &str) -> (Option<f64>, f64, f64) {
    let root = TempRoot::new(name);
    let start = utc("2026-12-02T09:00:00Z");
    let (seconds, clock) = movable_clock(start);
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: None,
        ledger: filled_ledger(
            &Utc,
            day_of("2026-10-25T00:00:00Z"),
            day_of("2026-11-30T00:00:00Z"),
            &[],
        ),
        memory_since: memory_floor(start - TimeDelta::minutes(30), &Utc),
    });
    let monday = utc("2026-11-30T00:00:00Z").date_naive();
    let denied = DeniedFolder::new(&root.path);
    assert!(
        source.cold_scan().is_err(),
        "an unreadable logs folder must not read as no Claude"
    );
    source.maintain_ledger();
    assert!(
        !source
            .ledger
            .as_ref()
            .is_some_and(|ledger| ledger.contains_day(monday, &Utc)),
        "Monday was captured as final from a memory that could not read the folder"
    );
    drop(denied);
    root.write(
        "p/mon.jsonl",
        &format!(
            "{}\n{}",
            prompt("2026-11-30T10:00:00.000Z"),
            opus_line("2026-11-30T10:01:00.000Z", "msg_mon", "end_turn")
        ),
        Some(epoch("2026-11-30T10:01:00Z")),
    );
    source.cold_scan().expect("the folder reads");
    let now = utc("2026-12-02T10:00:00Z");
    seconds.store(now.timestamp(), Ordering::SeqCst);
    source.maintain_ledger();
    let snapshot = source.snapshot();
    (
        snapshot.month_usd,
        snapshot.week_usd,
        month_truth(&root.path, None, &Utc, now),
    )
}

#[cfg(windows)]
#[test]
fn a_logs_folder_unreadable_at_the_start_does_not_freeze_this_week_at_zero() {
    let (month, week, truth) = folder_denied_at_start("root-denied");
    assert!(
        month.is_some_and(|usd| within(usd, truth)),
        "the week stayed wrong after the folder became readable: 30 days {month:?}, week {week}, truth {truth}"
    );
}
