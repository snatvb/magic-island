use crate::data::backfill::receive_thread_backfill;
use crate::data::tests::*;
use crate::data::*;
use magic_island_agent_claude::ClaudeSpec;
use magic_island_domain::period::memory_floor;
#[cfg(windows)]
use std::fs;
use std::sync::mpsc;

#[cfg(windows)]
fn log_lock(name: &str, locked: bool) {
    use std::os::windows::fs::OpenOptionsExt;
    let root = TempRoot::new(name);
    root.write(
        "p/far.jsonl",
        &format!(
            "{}\n{}",
            prompt("2026-11-22T10:00:00.000Z"),
            opus_line("2026-11-22T10:01:00.000Z", "msg_far", "end_turn")
        ),
        Some(epoch("2026-11-22T10:01:00Z")),
    );
    let now = utc("2026-12-02T12:00:00Z");
    let (_, clock) = movable_clock(now);
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: None,
        ledger: filled_ledger(
            &Utc,
            day_of("2026-11-03T00:00:00Z"),
            day_of("2026-11-30T00:00:00Z"),
            &[day_of("2026-11-22T00:00:00Z")],
        ),
        memory_since: memory_floor(now, &Utc),
    });
    source.cold_scan().expect("the scan succeeds");
    let lock = locked.then(|| {
        fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(root.path.join("p/far.jsonl"))
            .expect("the exclusive open succeeds")
    });
    source.run_ledger_backfill_sync();
    drop(lock);
    source.run_ledger_backfill_sync();

    let expected = month_truth(&root.path, None, &Utc, now);
    let month = source.snapshot().month_usd;
    assert!(
        month.is_none_or(|usd| within(usd, expected)),
        "a log the backfill could not open became a final day: month {month:?} vs truth {expected}"
    );
    assert!(month.is_some(), "the month stays unknown");
}

#[cfg(windows)]
#[test]
fn a_backfill_over_a_locked_log_is_not_stored_as_final() {
    log_lock("file-lock", true);
}

#[cfg(windows)]
#[test]
fn a_backfill_over_an_open_log_reads_it() {
    log_lock("file-lock-control", false);
}

#[test]
fn a_logs_dir_run_keeps_a_memory_ledger() {
    let root = TempRoot::new("logs-dir");
    root.write(
        "p/far.jsonl",
        &dated_session("2026-11-22", "msg_far"),
        Some(epoch("2026-11-22T10:01:00Z")),
    );
    let options = magic_island_store::cli::Options {
        logs_dir: Some(root.path.clone()),
        now: Some(utc("2026-12-02T12:00:00Z")),
        ..magic_island_store::cli::Options::default()
    };
    let settings = magic_island_settings::Settings::default();
    let mut source =
        crate::sources::source_from_options(&options, &settings).expect("a source from options");
    source.cold_scan().expect("scan");
    source.run_ledger_backfill_sync();
    let month = source.snapshot().month_usd;
    assert!(
        month.is_some(),
        "a --logs-dir run has no ledger at all, the 30-day total stays a dash"
    );
}

#[test]
fn the_backfill_counts_a_filtered_folders_money() {
    let root = TempRoot::new("filters");
    root.write(
        "p/far.jsonl",
        &dated_session("2026-11-22", "msg_far"),
        Some(epoch("2026-11-22T10:01:00Z")),
    );
    root.write(
        "x--t3-scratch-y/scratch.jsonl",
        &dated_session("2026-11-22", "msg_scratch"),
        Some(epoch("2026-11-22T10:01:00Z")),
    );
    let now = utc("2026-12-02T12:00:00Z");
    let (_, clock) = movable_clock(now);
    let mut source = DataSource::new(PriceTable::embedded(), clock, Utc)
        .with_agent(Arc::new(ClaudeSpec::new(
            root.path.clone(),
            vec!["--t3-scratch-".to_string()],
        )))
        .with_ledger(LedgerConfig {
            path: None,
            ledger: preseeded_ledger(now, &[far_day()]),
            memory_since: memory_floor(now, &Utc),
        });
    source.cold_scan().expect("the scan succeeds");
    let (tx, rx) = mpsc::channel();
    source.attach_backfill_tx(tx);
    source.start_ledger_backfill();
    receive_thread_backfill(&mut source, &rx);
    let month = source.snapshot().month_usd;
    assert!(
        month.is_some_and(|usd| within(usd, 8.0)),
        "the backfill lost a filtered folder's money: {month:?}"
    );
}

#[cfg(windows)]
fn log_locked_at_scan(name: &str, locked: bool) -> (Option<f64>, f64) {
    use std::os::windows::fs::OpenOptionsExt;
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
    let (_, clock) = movable_clock(start);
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
    let lock = locked.then(|| {
        fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(root.path.join("p/mon.jsonl"))
            .expect("the exclusive open succeeds")
    });
    source.cold_scan().expect("the folder reads");
    source.maintain_ledger();
    drop(lock);
    let ledger = source.ledger.take().expect("a ledger");
    let later = utc("2026-12-02T10:00:00Z");
    let (_, clock) = movable_clock(later);
    let mut restarted = root.source(clock).with_ledger(LedgerConfig {
        path: None,
        ledger,
        memory_since: memory_floor(later, &Utc),
    });
    restarted.cold_scan().expect("the folder reads");
    restarted.maintain_ledger();
    (
        restarted.snapshot().month_usd,
        month_truth(&root.path, None, &Utc, later),
    )
}

#[cfg(windows)]
#[test]
fn a_log_locked_during_the_cold_scan_is_not_captured_as_final() {
    let (month, truth) = log_locked_at_scan("scan-lock", true);
    assert!(
        month.is_none_or(|usd| within(usd, truth)),
        "a log the cold scan could not open was captured as a final day: month {month:?} vs truth {truth}"
    );
}

#[cfg(windows)]
#[test]
fn a_log_open_during_the_cold_scan_is_captured_as_final() {
    let (month, truth) = log_locked_at_scan("scan-lock-control", false);
    assert!(
        month.is_some_and(|usd| within(usd, truth)),
        "the open log was not captured: {month:?} vs truth {truth}"
    );
}
