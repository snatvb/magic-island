use super::*;

#[test]
fn the_loop_delivers_a_file_written_into_a_new_folder_after_an_event() {
    let root = TempRoot::new("loop-new-folder");
    let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
    let mut source = root.source(clock);
    source.cold_scan().expect("scan succeeds");
    let (events, snapshots, handle, time) = spawn_loop(source, loop_timings(50, 10_000));
    let initial = next_snapshot(&snapshots, Duration::from_secs(10));
    assert!(within(initial.today_usd, 0.0), "{:?}", initial.today_usd);

    let content = format!(
        "{}\n{}",
        prompt("2026-11-25T10:03:00.000Z"),
        opus_line("2026-11-25T10:04:00.000Z", "msg_n", "end_turn")
    );
    root.write("newproj/s2.jsonl", &content, None);
    events
        .send(changed(vec![root.path.join("newproj/s2.jsonl")]))
        .unwrap();
    time.run_for(Duration::from_millis(50));

    let updated = next_snapshot(&snapshots, Duration::from_secs(10));
    assert!(within(updated.today_usd, 4.0), "{:?}", updated.today_usd);
    drop(events);
    handle.join().expect("the loop thread ends");
}
