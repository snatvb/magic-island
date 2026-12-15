use super::*;

fn qwen_session(root: &TempRoot, name: &str) {
    let content = format!(
        "{}\n{}",
        prompt("2026-11-25T10:00:00.000Z"),
        assistant(
            "2026-11-25T10:01:00.000Z",
            "msg_q",
            "qwen3.8-flash-next",
            "end_turn",
            1_000_000,
            0,
        )
    );
    root.write(name, &content, None);
}

#[test]
fn a_prices_event_repries_a_session_model_in_the_snapshot() {
    let root = TempRoot::new("loop-prices");
    qwen_session(&root, "p/s1.jsonl");
    let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
    let mut source = root.source(clock);
    source.cold_scan().expect("scan succeeds");
    let (events, snapshots, handle, time) = spawn_loop(source, loop_timings(50, 10_000));
    let initial = next_snapshot(&snapshots, Duration::from_secs(2));
    assert!(within(initial.today_usd, 0.0), "{:?}", initial.today_usd);

    events
        .send(DataEvent::Prices(qwen_price(1.0).into()))
        .unwrap();
    time.run_for(Duration::from_millis(50));

    let repriced = next_snapshot(&snapshots, Duration::from_secs(2));
    assert!(within(repriced.today_usd, 1.0), "{:?}", repriced.today_usd);
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn two_prices_events_in_one_window_keep_only_the_last() {
    let root = TempRoot::new("loop-prices-batch");
    qwen_session(&root, "p/s1.jsonl");
    let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
    let mut source = root.source(clock);
    source.cold_scan().expect("scan succeeds");
    let (events, snapshots, handle, time) = spawn_loop(source, loop_timings(600, 10_000));
    next_snapshot(&snapshots, Duration::from_secs(2));

    events
        .send(DataEvent::Prices(qwen_price(1.0).into()))
        .unwrap();
    events
        .send(DataEvent::Prices(qwen_price(2.0).into()))
        .unwrap();
    time.run_for(Duration::from_millis(600));

    let batched = next_snapshot(&snapshots, Duration::from_secs(2));
    assert!(within(batched.today_usd, 2.0), "{:?}", batched.today_usd);
    time.run_for(Duration::from_millis(500));
    expect_no_snapshot(&snapshots, &time);
    drop(events);
    handle.join().expect("the loop thread ends");
}
