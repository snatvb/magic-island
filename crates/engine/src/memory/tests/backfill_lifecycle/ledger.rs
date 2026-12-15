use super::*;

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
        source.start_ledger_backfill(Instant::now());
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
    let held = magic_island_store::write_atomically(&path, "new");
    let temp_left = root.path.join("days.json.tmp").exists();
    drop(reader);
    let later = magic_island_store::write_atomically(&path, "newer");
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
    source.start_ledger_backfill(Instant::now());
    source.start_ledger_backfill(Instant::now());
    receive_thread_backfill(&mut source, &rx);
    assert!(rx.recv_timeout(Duration::from_millis(500)).is_err());
    source.start_ledger_backfill(Instant::now());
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
    assert!(land_backfill_days(
        &mut source,
        vec![(far_day(), day.clone())]
    ));
    assert!(!land_backfill_days(&mut source, vec![(far_day(), day)]));
    assert!(!land_backfill_days(&mut source, Vec::new()));
}

#[test]
fn a_day_is_saved_before_the_backfill_ends_and_is_not_planned_again() {
    let root = TempRoot::new("backfill-progress");
    root.write(
        "p/far.jsonl",
        &dated_session("2026-11-22", "msg_far"),
        Some(epoch("2026-11-22T10:01:00Z")),
    );
    root.write(
        "p/second.jsonl",
        &dated_session("2026-11-23", "msg_second"),
        Some(epoch("2026-11-23T10:01:00Z")),
    );
    let path = ledger_file(&root, "progress");
    let now = utc("2026-12-02T12:00:00Z");
    let missing = [far_day(), utc("2026-11-23T00:00:00Z").date_naive()];
    let (_, clock) = movable_clock(now);
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: Some(path.clone()),
        ledger: preseeded_ledger(now, &missing),
        memory_since: memory_floor(now, &Utc),
    });
    source.cold_scan().expect("the scan succeeds");
    let (tx, rx) = mpsc::channel();
    source.attach_backfill_tx(tx);
    source.start_ledger_backfill(Instant::now());
    let first = rx.recv_timeout(Duration::from_secs(5)).expect("a backfill");
    let BackfillMessage::Day { date, .. } = &first else {
        panic!("the first message is not a day: {first:?}");
    };
    let saved_date = *date;
    assert_eq!(saved_date, missing[1], "the newest day comes first");
    source.receive_backfill(first, Instant::now());
    let saved = Ledger::from_json(&fs::read_to_string(&path).expect("the day is saved"))
        .expect("the saved ledger parses");
    assert!(
        saved.contains_day(saved_date, &Utc),
        "the first day was not saved"
    );

    let (_, reopen_clock) = movable_clock(now);
    let mut reopened = root.source(reopen_clock).with_ledger(LedgerConfig {
        path: Some(path.clone()),
        ledger: saved,
        memory_since: memory_floor(now, &Utc),
    });
    reopened.cold_scan().expect("the scan succeeds");
    let planned = reopened.sync_plan(now).expect("a plan").backfill_dates;
    assert!(
        !planned.contains(&saved_date),
        "the saved day is planned again: {planned:?}"
    );
    assert_eq!(
        planned,
        [missing[0]],
        "the unsaved day is not planned: {planned:?}"
    );
    receive_thread_backfill(&mut source, &rx);
}

#[test]
fn a_day_counted_before_a_recount_is_ignored_and_its_end_does_not_hold_the_next_start() {
    let root = TempRoot::new("stale-generation");
    let now = utc("2026-12-02T12:00:00Z");
    let (_, clock) = movable_clock(now);
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: None,
        ledger: preseeded_ledger(now, &[far_day()]),
        memory_since: memory_floor(now, &Utc),
    });
    source.cold_scan().expect("the scan succeeds");
    let (tx, _rx) = mpsc::channel();
    source.attach_backfill_tx(tx);
    source.backfill_running = true;
    let generation = source.backfill_generation;
    source.recount_ledger();
    let (start, end) = day_bounds(far_day(), &Utc);
    source.receive_backfill(
        BackfillMessage::Day {
            generation,
            date: far_day(),
            day: LedgerDay::empty(start, end),
        },
        Instant::now(),
    );
    assert!(
        !source
            .ledger
            .as_ref()
            .is_some_and(|ledger| ledger.contains_day(far_day(), &Utc)),
        "a day counted before the recount was stored"
    );
    source.receive_backfill(
        BackfillMessage::Done {
            generation,
            outcome: BackfillOutcome::Finished,
        },
        Instant::now(),
    );
    assert!(!source.backfill_running);
    source.start_ledger_backfill(Instant::now());
    assert!(
        source.backfill_running,
        "the backfill waited for the retry after a recount"
    );
}
