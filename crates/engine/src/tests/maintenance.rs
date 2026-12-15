use super::*;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::thread;

#[test]
fn maintenance_keeps_a_session_inside_the_seven_days() {
    let root = TempRoot::new("maintenance-forgets");
    let old = format!(
        "{}\n{}",
        prompt("2026-11-19T12:00:00.000Z"),
        opus_line("2026-11-19T12:01:00.000Z", "msg_old", "end_turn")
    );
    root.write("p/old.jsonl", &old, None);
    let (_, clock) = movable_clock(utc("2026-11-25T06:20:00Z"));
    let mut source = root.source(clock);
    source.cold_scan().expect("scan succeeds");
    let (events, receiver) = mpsc::channel::<DataEvent>();
    let (left_over, left_over_rx) = mpsc::channel();
    let time = ManualTime::new();
    let loop_time = time.clone();
    let handle = thread::spawn(move || {
        run_loop(
            source,
            receiver,
            loop_time,
            loop_timings(20, 50),
            outputs(
                move |source| {
                    let _ = left_over.send(source.sessions().count());
                },
                |_| {},
                |_| {},
                |_| {},
            ),
        )
    });

    time.run_for(Duration::from_millis(50));
    let first = left_over_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("maintenance runs");
    assert_eq!(first, 1, "run_loop keeps the session inside the seven days");
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn maintenance_waits_for_the_idle_rebuild() {
    let root = TempRoot::new("maintenance-early");
    let (_, clock) = movable_clock(utc("2026-11-25T10:00:00Z"));
    let maintenance = Arc::new(AtomicUsize::new(0));
    let (events, snapshots, handle, time) = spawn_loop_counting(
        root.source(clock),
        loop_timings(50, 10_000),
        Arc::clone(&maintenance),
    );
    next_snapshot(&snapshots, Duration::from_secs(2));

    time.run_for(Duration::from_millis(9_999));
    assert_eq!(maintenance_count(&maintenance), 0);
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn maintenance_runs_on_idle_timeouts() {
    let root = TempRoot::new("maintenance-timeouts");
    let (_, clock) = movable_clock(utc("2026-11-25T10:00:00Z"));
    let maintenance = Arc::new(AtomicUsize::new(0));
    let (events, snapshots, handle, time) = spawn_loop_counting(
        root.source(clock),
        loop_timings(50, 100),
        Arc::clone(&maintenance),
    );
    next_snapshot(&snapshots, Duration::from_secs(2));

    time.run_in_steps(Duration::from_millis(1_100), Duration::from_millis(100));
    assert!(
        maintenance_count(&maintenance) >= 2,
        "{}",
        maintenance_count(&maintenance)
    );
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn maintenance_runs_between_events_too() {
    let root = TempRoot::new("maintenance-events");
    root.write("p/s1.jsonl", &prompt("2026-11-25T10:00:00.000Z"), None);
    let file = root.path.join("p/s1.jsonl");
    let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
    let maintenance = Arc::new(AtomicUsize::new(0));
    let (events, snapshots, handle, time) = spawn_loop_counting(
        root.source(clock),
        loop_timings(20, 500),
        Arc::clone(&maintenance),
    );
    next_snapshot(&snapshots, Duration::from_secs(2));

    for _ in 0..45 {
        events.send(changed(vec![file.clone()])).unwrap();
        time.run_for(Duration::from_millis(50));
    }
    assert!(
        maintenance_count(&maintenance) >= 2,
        "{}",
        maintenance_count(&maintenance)
    );
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn maintenance_holds_back_while_events_keep_coming() {
    let root = TempRoot::new("maintenance-hold");
    root.write("p/s1.jsonl", &prompt("2026-11-25T10:00:00.000Z"), None);
    let file = root.path.join("p/s1.jsonl");
    let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
    let maintenance = Arc::new(AtomicUsize::new(0));
    let (events, snapshots, handle, time) = spawn_loop_counting(
        root.source(clock),
        loop_timings(20, 2_000),
        Arc::clone(&maintenance),
    );
    next_snapshot(&snapshots, Duration::from_secs(2));

    for _ in 0..3 {
        events.send(changed(vec![file.clone()])).unwrap();
        time.run_for(Duration::from_millis(50));
    }
    assert_eq!(maintenance_count(&maintenance), 0);
    drop(events);
    handle.join().expect("the loop thread ends");
}
