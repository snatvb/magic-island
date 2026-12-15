use super::*;
use std::sync::atomic::Ordering;

#[test]
fn a_cold_scan_reads_fresh_files_and_their_sessions_reach_the_snapshot() {
    let root = TempRoot::new("scan-fresh");
    let a = format!(
        "{}\n{}",
        prompt("2026-11-25T06:05:00.000Z"),
        opus_line("2026-11-25T06:06:00.000Z", "msg_a", "end_turn")
    );
    let b = format!(
        "{}\n{}",
        prompt("2026-11-25T07:00:00.000Z"),
        opus_line("2026-11-25T07:01:00.000Z", "msg_b", "end_turn")
    );
    root.write("p/a.jsonl", &a, None);
    root.write("p/b.jsonl", &b, None);
    let (_, clock) = movable_clock(utc("2026-11-25T06:20:00Z"));
    let mut source = root.source(clock);

    let report = source.cold_scan().expect("scan succeeds");
    assert_eq!(report.files, 2);

    let snapshot = source.snapshot();
    let names: Vec<String> = snapshot.rows.iter().map(|row| row.name.clone()).collect();
    assert_eq!(names, vec!["b".to_string(), "a".to_string()]);
    assert!(within(snapshot.today_usd, 8.0), "{:?}", snapshot.today_usd);
}

#[test]
fn a_file_inside_the_seven_days_is_read() {
    let root = TempRoot::new("scan-old");
    let content = opus_line("2026-11-25T06:05:00.000Z", "msg_a", "end_turn");
    root.write("p/old.jsonl", &content, Some(epoch("2026-11-22T12:00:00Z")));
    let (_, clock) = movable_clock(utc("2026-11-25T06:20:00Z"));
    let mut source = root.source(clock);

    let report = source.cold_scan().expect("scan succeeds");
    assert_eq!(report.files, 1);
}

#[test]
fn the_main_file_is_read_first_so_a_later_subagent_response_closes_the_turn() {
    let root = TempRoot::new("scan-order");
    let main = format!(
        "{}\n{}",
        prompt("2026-11-25T10:00:00.000Z"),
        opus_line("2026-11-25T10:01:00.000Z", "msg_m", "tool_use")
    );
    let sub = assistant(
        "2026-11-25T10:30:00.000Z",
        "msg_s",
        "claude-opus-5-5",
        "end_turn",
        0,
        0,
    );
    root.write("p/s1.jsonl", &main, Some(epoch("2026-11-24T00:00:02Z")));
    root.write(
        "p/s1/subagents/a.jsonl",
        &sub,
        Some(epoch("2026-11-24T00:00:01Z")),
    );
    let (_, clock) = movable_clock(utc("2026-11-25T10:35:00Z"));
    let mut source = root.source(clock);
    source.cold_scan().expect("scan succeeds");

    let snapshot = source.snapshot();
    assert_eq!(snapshot.rows.len(), 1);
    assert_eq!(snapshot.rows[0].running_since, None);
}

#[test]
fn the_snapshot_reads_the_clock_on_every_call() {
    let root = TempRoot::new("clock-per-call");
    let content = format!(
        "{}\n{}",
        prompt("2026-11-25T10:00:00.000Z"),
        opus_line("2026-11-25T10:01:00.000Z", "msg_m", "tool_use")
    );
    root.write("p/s1.jsonl", &content, None);
    let (seconds, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
    let mut source = root.source(clock);
    source.cold_scan().expect("scan succeeds");

    let early = source.snapshot();
    assert_eq!(
        early.rows[0].running_since,
        Some(utc("2026-11-25T10:00:00Z"))
    );

    seconds.store(utc("2026-11-25T10:20:00Z").timestamp(), Ordering::SeqCst);
    let late = source.snapshot();
    assert_eq!(late.rows[0].running_since, None);
}

#[test]
fn a_missing_root_scans_as_no_claude_sessions() {
    let root = TempRoot::missing("no-root");
    let (_, clock) = movable_clock(utc("2026-11-25T06:20:00Z"));
    let mut source = root.source(clock);

    let report = source
        .cold_scan()
        .expect("a logs folder that was never there means no Claude");
    assert_eq!(report.files, 0);
    let snapshot = source.snapshot();
    assert_eq!(snapshot.collapsed, Collapsed::Idle { usd: Some(0.0) });
    assert!(snapshot.rows.is_empty());
}
