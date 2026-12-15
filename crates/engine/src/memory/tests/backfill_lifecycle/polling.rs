use super::*;

fn backfill_stop_noted(source: &mut DataSource<Utc>) -> bool {
    let deadline = Instant::now() + Duration::from_secs(1);
    while Instant::now() < deadline {
        if source.note_backfill_stopped(Instant::now()) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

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
    let (events, _snapshots, handle, time) = spawn_loop(source, LoopTimings::default());
    time.run_in_steps(Duration::from_millis(300), BACKFILL_POLL);
    let before = calls.load(Ordering::SeqCst);
    time.run_in_steps(Duration::from_secs(2), BACKFILL_POLL);
    let wakes = calls.load(Ordering::SeqCst) - before;
    drop(events);
    handle.join().expect("the loop ends");
    assert!(
        wakes < 3,
        "with no backfill thread left the loop still wakes {wakes} times in 2 s"
    );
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
    source.start_ledger_backfill(Instant::now());
    assert!(
        rx.recv_timeout(Duration::from_millis(300)).is_err() && !source.backfill_running,
        "a backfill restarted before the hour"
    );
    source.backfill_running = true;
    let (release, gate) = mpsc::channel::<()>();
    source.backfill_join = Some(std::thread::spawn(move || {
        let _ = gate.recv();
    }));
    assert!(
        !source.note_backfill_stopped(Instant::now()),
        "a live thread counted as dead"
    );
    let (events, _snapshots, handle, time) = spawn_loop(source, LoopTimings::default());
    time.run_in_steps(Duration::from_millis(400), BACKFILL_POLL);
    drop(release);
    time.keep_pace_until(BACKFILL_POLL, || {
        time.waits()
            .last()
            .is_some_and(|wait| *wait > BACKFILL_POLL)
    });
    let before = calls.load(Ordering::SeqCst);
    time.run_in_steps(Duration::from_secs(2), BACKFILL_POLL);
    let wakes = calls.load(Ordering::SeqCst) - before;
    drop(events);
    handle.join().expect("the loop ends");
    assert!(wakes < 3, "the loop still polls: {wakes}");
}
