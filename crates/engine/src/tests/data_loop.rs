use super::*;
use std::sync::atomic::Ordering;
use std::thread;

fn spawned_source(root: &TempRoot, instant: &str) -> (Sender<DataEvent>, Receiver<IslandSnapshot>) {
    let (_, clock) = movable_clock(utc(instant));
    let (snapshots, snapshots_rx) = mpsc::channel();
    let events = spawn_data_thread(
        root.source(clock),
        outputs(
            |_| {},
            move |snapshot| {
                let _ = snapshots.send(snapshot);
            },
            |_| {},
            |_| {},
        ),
    )
    .expect("the data thread starts");
    (events, snapshots_rx)
}

#[test]
fn the_default_timings_batch_a_quarter_second_and_rebuild_every_half_minute() {
    let timings = LoopTimings::default();
    assert_eq!(timings.batch, Duration::from_millis(250));
    assert_eq!(timings.idle_rebuild, Duration::from_secs(30));
}

#[test]
fn the_loop_delivers_the_initial_snapshot_and_returns_when_the_sender_drops() {
    let root = TempRoot::new("loop-initial");
    let (_, clock) = movable_clock(utc("2026-11-25T10:00:00Z"));
    let (events, snapshots, handle, time) =
        spawn_loop(root.source(clock), loop_timings(50, 10_000));

    let initial = next_snapshot(&snapshots, Duration::from_millis(300));
    assert!(within(initial.today_usd, 0.0));
    time.run_for(Duration::from_millis(300));
    expect_no_snapshot(&snapshots, &time);

    drop(events);
    let started = Instant::now();
    handle.join().expect("the loop thread ends");
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "the loop thread took {:?}",
        started.elapsed()
    );
}

#[test]
fn the_loop_delivers_an_appended_line_after_an_event() {
    let root = TempRoot::new("loop-append");
    root.write("p/s1.jsonl", &prompt("2026-11-25T10:00:00.000Z"), None);
    let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
    let mut source = root.source(clock);
    source.cold_scan().expect("scan succeeds");
    let (events, snapshots, handle, time) = spawn_loop(source, loop_timings(50, 10_000));
    assert!(within(
        next_snapshot(&snapshots, Duration::from_secs(2)).today_usd,
        0.0
    ));

    let file = root.path.join("p/s1.jsonl");
    append_line(
        &file,
        &opus_line("2026-11-25T10:04:00.000Z", "msg_a", "end_turn"),
    );
    events.send(changed(vec![file])).unwrap();
    time.run_for(Duration::from_millis(50));

    let updated = next_snapshot(&snapshots, Duration::from_secs(2));
    assert!(within(updated.today_usd, 4.0), "{:?}", updated.today_usd);
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn events_in_one_window_become_a_single_snapshot() {
    let root = TempRoot::new("loop-batch");
    for name in ["a", "b", "c"] {
        root.write(
            &format!("p/{name}.jsonl"),
            &prompt("2026-11-25T10:00:00.000Z"),
            None,
        );
    }
    let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
    let mut source = root.source(clock);
    source.cold_scan().expect("scan succeeds");
    let (events, snapshots, handle, time) = spawn_loop(source, loop_timings(1_000, 10_000));
    next_snapshot(&snapshots, Duration::from_secs(2));

    for (index, name) in ["a", "b", "c"].iter().enumerate() {
        let file = root.path.join(format!("p/{name}.jsonl"));
        append_line(
            &file,
            &opus_line(
                &format!("2026-11-25T10:0{index}:00.000Z"),
                &format!("msg_{name}"),
                "end_turn",
            ),
        );
        events.send(changed(vec![file])).unwrap();
        time.run_for(Duration::from_millis(50));
    }
    time.run_for(Duration::from_millis(1_000));

    let batched = next_snapshot(&snapshots, Duration::from_secs(2));
    assert!(within(batched.today_usd, 12.0), "{:?}", batched.today_usd);
    time.run_for(Duration::from_millis(500));
    expect_no_snapshot(&snapshots, &time);
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn events_in_separate_windows_become_separate_snapshots() {
    let root = TempRoot::new("loop-separate");
    root.write("p/s1.jsonl", &prompt("2026-11-25T10:00:00.000Z"), None);
    let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
    let mut source = root.source(clock);
    source.cold_scan().expect("scan succeeds");
    let (events, snapshots, handle, time) = spawn_loop(source, loop_timings(50, 10_000));
    next_snapshot(&snapshots, Duration::from_secs(2));

    let file = root.path.join("p/s1.jsonl");
    append_line(
        &file,
        &opus_line("2026-11-25T10:01:00.000Z", "msg_a", "end_turn"),
    );
    events.send(changed(vec![file.clone()])).unwrap();
    time.run_for(Duration::from_millis(600));
    append_line(
        &file,
        &opus_line("2026-11-25T10:03:00.000Z", "msg_b", "end_turn"),
    );
    events.send(changed(vec![file])).unwrap();
    time.run_for(Duration::from_millis(50));

    let first = next_snapshot(&snapshots, Duration::from_secs(2));
    assert!(within(first.today_usd, 4.0), "{:?}", first.today_usd);
    let second = next_snapshot(&snapshots, Duration::from_secs(2));
    assert!(within(second.today_usd, 8.0), "{:?}", second.today_usd);
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn an_event_for_a_file_without_new_lines_delivers_nothing() {
    let root = TempRoot::new("loop-unchanged");
    let content = format!(
        "{}\n{}",
        prompt("2026-11-25T10:00:00.000Z"),
        opus_line("2026-11-25T10:01:00.000Z", "msg_a", "end_turn")
    );
    root.write("p/s1.jsonl", &content, None);
    let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
    let mut source = root.source(clock);
    source.cold_scan().expect("scan succeeds");
    let (events, snapshots, handle, time) = spawn_loop(source, loop_timings(50, 10_000));
    let initial = next_snapshot(&snapshots, Duration::from_secs(2));
    assert!(within(initial.today_usd, 4.0));

    events
        .send(changed(vec![root.path.join("p/s1.jsonl")]))
        .unwrap();
    time.run_for(Duration::from_millis(400));
    expect_no_snapshot(&snapshots, &time);
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn an_event_for_a_missing_path_does_not_stop_the_next_update() {
    let root = TempRoot::new("loop-missing");
    root.write("p/s1.jsonl", &prompt("2026-11-25T10:00:00.000Z"), None);
    let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
    let mut source = root.source(clock);
    source.cold_scan().expect("scan succeeds");
    let (events, snapshots, handle, time) = spawn_loop(source, loop_timings(50, 10_000));
    next_snapshot(&snapshots, Duration::from_secs(2));

    events
        .send(changed(vec![root.path.join("p/gone.jsonl")]))
        .unwrap();
    let file = root.path.join("p/s1.jsonl");
    append_line(
        &file,
        &opus_line("2026-11-25T10:02:00.000Z", "msg_a", "end_turn"),
    );
    events.send(changed(vec![file])).unwrap();
    time.run_for(Duration::from_millis(50));

    let updated = next_snapshot(&snapshots, Duration::from_secs(2));
    assert!(within(updated.today_usd, 4.0), "{:?}", updated.today_usd);
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn a_clock_move_closes_a_running_turn_without_events() {
    let root = TempRoot::new("loop-idle-rule");
    let content = format!(
        "{}\n{}",
        prompt("2026-11-25T10:00:00.000Z"),
        opus_line("2026-11-25T10:01:00.000Z", "msg_m", "tool_use")
    );
    root.write("p/s1.jsonl", &content, None);
    let (seconds, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
    let mut source = root.source(clock);
    source.cold_scan().expect("scan succeeds");
    let (events, snapshots, handle, time) = spawn_loop(source, loop_timings(50, 50));

    let running = next_snapshot(&snapshots, Duration::from_secs(2));
    assert_eq!(
        running.rows[0].running_since,
        Some(utc("2026-11-25T10:00:00Z"))
    );

    seconds.store(utc("2026-11-25T10:20:00Z").timestamp(), Ordering::SeqCst);
    time.run_for(Duration::from_millis(50));
    let settled = next_snapshot(&snapshots, Duration::from_secs(2));
    assert_eq!(settled.rows[0].running_since, None);
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn timeouts_do_not_re_deliver_an_unchanged_snapshot() {
    let root = TempRoot::new("loop-timeout-equal");
    let content = format!(
        "{}\n{}",
        prompt("2026-11-25T10:00:00.000Z"),
        opus_line("2026-11-25T10:01:00.000Z", "msg_a", "end_turn")
    );
    root.write("p/s1.jsonl", &content, None);
    let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
    let mut source = root.source(clock);
    source.cold_scan().expect("scan succeeds");
    let (events, snapshots, handle, time) = spawn_loop(source, loop_timings(50, 20));

    let initial = next_snapshot(&snapshots, Duration::from_millis(300));
    assert!(within(initial.today_usd, 4.0));
    time.run_in_steps(Duration::from_millis(300), Duration::from_millis(20));
    expect_no_snapshot(&snapshots, &time);
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn a_sender_dropped_during_a_batch_still_delivers_that_batch() {
    let root = TempRoot::new("loop-drop-mid-batch");
    root.write("p/s1.jsonl", &prompt("2026-11-25T10:00:00.000Z"), None);
    let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
    let source = root.source(clock);
    let (events, snapshots, handle, _time) = spawn_loop(source, loop_timings(500, 10_000));
    assert!(within(
        next_snapshot(&snapshots, Duration::from_secs(2)).today_usd,
        0.0
    ));

    let file = root.path.join("p/s1.jsonl");
    append_line(
        &file,
        &opus_line("2026-11-25T10:04:00.000Z", "msg_a", "end_turn"),
    );
    events.send(changed(vec![file])).unwrap();
    drop(events);

    let batched = next_snapshot(&snapshots, Duration::from_secs(2));
    assert!(within(batched.today_usd, 4.0), "{:?}", batched.today_usd);
    handle.join().expect("the loop thread ends");
}

#[test]
fn the_data_thread_serves_an_idle_snapshot_without_a_root() {
    let root = TempRoot::missing("thread-no-root");
    let (events, snapshots) = spawned_source(&root, "2026-11-25T10:05:00Z");

    let snapshot = next_snapshot(&snapshots, Duration::from_secs(5));
    assert_eq!(snapshot.collapsed, Collapsed::Idle { usd: Some(0.0) });
    drop(events);
}

#[test]
fn the_data_thread_is_named_data() {
    let root = TempRoot::missing("thread-name");
    let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
    let (snapshots, snapshots_rx) = mpsc::channel();
    let (names, names_rx) = mpsc::channel();
    let events = spawn_data_thread(
        root.source(clock),
        outputs(
            |_| {},
            move |snapshot| {
                let _ = names.send(thread::current().name().unwrap_or_default().to_string());
                let _ = snapshots.send(snapshot);
            },
            |_| {},
            |_| {},
        ),
    )
    .expect("the data thread starts");

    next_snapshot(&snapshots_rx, Duration::from_secs(5));
    let name = names_rx
        .recv_timeout(Duration::from_secs(1))
        .expect("a name arrives");
    assert_eq!(name, "data");
    drop(events);
}
