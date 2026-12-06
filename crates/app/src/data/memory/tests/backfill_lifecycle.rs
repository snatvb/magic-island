use super::*;
use magic_island_agent_opencode::OpenCodeSpec;
use magic_island_core::ledger::day_bounds;
use magic_island_core::period::memory_floor;
use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;

#[test]
fn a_dead_backfill_does_not_keep_the_loop_polling() {
    let root = TempRoot::new("dead-backfill");
    let marker = root.path.join("opencode.db");
    fs::write(&marker, b"").expect("marker file");
    let now = utc("2026-12-02T12:00:00Z");
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&calls);
    let clock: Clock = Box::new(move || {
        counted.fetch_add(1, Ordering::SeqCst);
        now
    });
    let mut source = root
        .source(clock)
        .with_agent(Arc::new(OpenCodeSpec::new(marker)))
        .with_ledger(LedgerConfig {
            path: None,
            ledger: preseeded_ledger(now, &[]),
            memory_since: memory_floor(now, &Utc),
        });
    source.backfill_running = true;
    let (events, _snapshots, handle) = spawn_loop(source, LoopTimings::default());
    std::thread::sleep(Duration::from_millis(300));
    let before = calls.load(Ordering::SeqCst);
    std::thread::sleep(Duration::from_secs(2));
    let wakes = calls.load(Ordering::SeqCst) - before;
    drop(events);
    handle.join().expect("the loop ends");
    assert!(
        wakes < 3,
        "with no backfill thread left the loop still wakes {wakes} times in 2 s"
    );
}

#[test]
fn idle_maintenance_does_not_rewrite_the_ledger() {
    let root = TempRoot::new("idle-save");
    let path = root.path.join("days.json");
    let now = utc("2026-12-02T12:00:00Z");
    let (_, clock) = movable_clock(now);
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: Some(path.clone()),
        ledger: preseeded_ledger(now, &[]),
        memory_since: memory_floor(now, &Utc),
    });
    source.cold_scan().expect("scan");
    source.maintain_ledger();
    let _ = fs::remove_file(&path);
    for _ in 0..5 {
        source.maintain_ledger();
        source.start_ledger_backfill();
    }
    assert!(
        !path.exists(),
        "an idle maintenance tick rewrote the ledger file"
    );
}

#[test]
fn a_save_into_a_blocked_folder_keeps_the_month_in_memory() {
    let root = TempRoot::new("blocked");
    root.write(
        "p/far.jsonl",
        &dated_session("2026-11-22", "msg_far"),
        Some(epoch("2026-11-22T10:01:00Z")),
    );
    let blocker = root.path.join("not-a-folder");
    fs::write(&blocker, b"x").expect("blocker file");
    let now = utc("2026-12-02T12:00:00Z");
    let (_, clock) = movable_clock(now);
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: Some(blocker.join("days.json")),
        ledger: preseeded_ledger(now, &[far_day()]),
        memory_since: memory_floor(now, &Utc),
    });
    source.cold_scan().expect("the scan succeeds");
    source.run_ledger_backfill_sync();
    assert!(source.ledger_warned, "the failed save was not reported");
    assert!(within(source.snapshot().month_usd.expect("month"), 4.0));
}

#[cfg(windows)]
#[test]
fn a_held_ledger_file_fails_once_and_the_next_save_lands() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = TempRoot::new("held");
    let path = root.path.join("days.json");
    fs::write(&path, "old").expect("old file");
    let reader = fs::OpenOptions::new()
        .read(true)
        .share_mode(0x1)
        .open(&path)
        .expect("held without delete sharing");
    let held = crate::config::write_atomically(&path, "new");
    let temp_left = root.path.join("days.json.tmp").exists();
    drop(reader);
    let later = crate::config::write_atomically(&path, "newer");
    let text = fs::read_to_string(&path).expect("file");
    assert!(held.is_err());
    assert!(!temp_left);
    assert!(later.is_ok());
    assert_eq!(text, "newer");
}

#[test]
fn two_starts_run_one_backfill() {
    let root = TempRoot::new("one-backfill");
    root.write(
        "p/far.jsonl",
        &dated_session("2026-11-22", "msg_far"),
        Some(epoch("2026-11-22T10:01:00Z")),
    );
    let now = utc("2026-12-02T12:00:00Z");
    let (_, clock) = movable_clock(now);
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: None,
        ledger: preseeded_ledger(now, &[far_day()]),
        memory_since: memory_floor(now, &Utc),
    });
    source.cold_scan().expect("the scan succeeds");
    let (tx, rx) = mpsc::channel();
    source.attach_backfill_tx(tx);
    source.start_ledger_backfill();
    source.start_ledger_backfill();
    let first = rx.recv_timeout(Duration::from_secs(5)).expect("a backfill");
    assert!(rx.recv_timeout(Duration::from_millis(500)).is_err());
    source.finish_ledger_backfill(first);
    source.start_ledger_backfill();
    assert!(!source.backfill_running, "a second backfill started");
    assert!(within(source.snapshot().month_usd.expect("month"), 4.0));
}

#[test]
fn finishing_a_backfill_reports_whether_it_stored_a_new_day() {
    let root = TempRoot::new("finish-stored");
    let now = utc("2026-12-02T12:00:00Z");
    let (start, end) = day_bounds(far_day(), &Utc);
    let day = LedgerDay::empty(start, end);
    let (_, clock) = movable_clock(now);
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: None,
        ledger: preseeded_ledger(now, &[far_day()]),
        memory_since: memory_floor(now, &Utc),
    });
    assert!(source.finish_ledger_backfill(vec![(far_day(), day.clone())]));
    assert!(!source.finish_ledger_backfill(vec![(far_day(), day)]));
    assert!(!source.finish_ledger_backfill(Vec::new()));
}

fn backfill_stop_noted(source: &mut DataSource<Utc>) -> bool {
    let deadline = Instant::now() + Duration::from_secs(1);
    while Instant::now() < deadline {
        if source.note_backfill_stopped() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

#[test]
fn a_finished_backfill_thread_stops_the_polling_and_waits_an_hour() {
    let root = TempRoot::new("finished-backfill");
    let now = utc("2026-12-02T12:00:00Z");
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&calls);
    let clock: Clock = Box::new(move || {
        counted.fetch_add(1, Ordering::SeqCst);
        now
    });
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: None,
        ledger: preseeded_ledger(now, &[day_of("2026-11-22T00:00:00Z")]),
        memory_since: memory_floor(now, &Utc),
    });
    source.backfill_running = true;
    source.backfill_join = Some(std::thread::spawn(|| {}));
    assert!(
        backfill_stop_noted(&mut source),
        "a finished backfill thread was not noticed within one second"
    );
    assert!(!source.backfill_running);
    assert!(
        source
            .backfill_retry
            .is_some_and(|at| at > Instant::now() + Duration::from_secs(3_000)),
        "the hourly retry is not armed"
    );
    let (tx, rx) = mpsc::channel();
    source.attach_backfill_tx(tx);
    source.start_ledger_backfill();
    assert!(
        rx.recv_timeout(Duration::from_millis(300)).is_err() && !source.backfill_running,
        "a backfill restarted before the hour"
    );
    source.backfill_running = true;
    source.backfill_join = Some(std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(400));
    }));
    assert!(
        !source.note_backfill_stopped(),
        "a live thread counted as dead"
    );
    let (events, _snapshots, handle) = spawn_loop(source, LoopTimings::default());
    std::thread::sleep(Duration::from_millis(900));
    let before = calls.load(Ordering::SeqCst);
    std::thread::sleep(Duration::from_secs(2));
    let wakes = calls.load(Ordering::SeqCst) - before;
    drop(events);
    handle.join().expect("the loop ends");
    assert!(wakes < 3, "the loop still polls: {wakes}");
}

#[test]
fn a_period_switch_before_the_backfill_lands_redelivers_the_new_period() {
    let root = TempRoot::new("usage-backfill-switch");
    root.write(
        "p/near.jsonl",
        &dated_session("2026-11-27", "msg_near"),
        Some(epoch("2026-11-27T10:01:00Z")),
    );
    let now = utc("2026-12-02T12:00:00Z");
    let (_, clock) = movable_clock(now);
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: None,
        ledger: preseeded_ledger(
            now,
            &[
                day_of("2026-11-25T00:00:00Z"),
                day_of("2026-11-27T00:00:00Z"),
            ],
        ),
        memory_since: memory_floor(now, &Utc),
    });
    source.cold_scan().expect("the scan succeeds");
    let (events, reports_rx, _snapshots, handle) = spawn_usage_loop(source);
    events
        .send(DataEvent::UsageRequested(UsagePeriod::Days7))
        .unwrap();

    let first = reports_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the weekly report arrives");
    assert_eq!(first.period, UsagePeriod::Days7);
    assert!(first.complete, "the seven days come from memory");

    events
        .send(DataEvent::UsageRequested(UsagePeriod::Days30))
        .unwrap();
    let second = reports_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the monthly report arrives");
    assert_eq!(second.period, UsagePeriod::Days30);
    assert!(!second.complete);

    let third = reports_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the stored day brings a second monthly report");
    assert_eq!(third.period, UsagePeriod::Days30);
    assert!(third.complete, "the stored day completes the month");
    assert!(within(third.usd, 4.0), "{}", third.usd);
    expect_no_report(&reports_rx, Duration::from_millis(500));
    drop(events);
    handle.join().expect("the loop thread ends");
}
