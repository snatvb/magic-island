use super::*;

#[test]
fn ingest_changed_reads_a_line_appended_after_the_cold_scan() {
    let root = TempRoot::new("ingest-append");
    root.write("p/s1.jsonl", &prompt("2026-11-25T10:00:00.000Z"), None);
    let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
    let mut source = root.source(clock);
    source.cold_scan().expect("scan succeeds");

    let file = root.path.join("p/s1.jsonl");
    append_line(
        &file,
        &opus_line("2026-11-25T10:02:00.000Z", "msg_a", "end_turn"),
    );
    let count = source.read_changed(Provider::Claude, vec![file]);

    assert_eq!(count, 1);
    assert!(
        within(source.snapshot().today_usd, 4.0),
        "{:?}",
        source.snapshot().today_usd
    );
}

#[test]
fn ingest_changed_skips_a_missing_file_and_reads_the_rest() {
    let root = TempRoot::new("ingest-missing");
    root.write("p/s1.jsonl", &prompt("2026-11-25T10:00:00.000Z"), None);
    let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
    let mut source = root.source(clock);
    source.cold_scan().expect("scan succeeds");

    let file = root.path.join("p/s1.jsonl");
    append_line(
        &file,
        &opus_line("2026-11-25T10:02:00.000Z", "msg_a", "end_turn"),
    );
    let count = source.read_changed(
        Provider::Claude,
        vec![root.path.join("p/missing.jsonl"), file],
    );

    assert_eq!(count, 2);
    assert!(
        within(source.snapshot().today_usd, 4.0),
        "{:?}",
        source.snapshot().today_usd
    );
}

#[test]
fn ingest_changed_counts_a_repeated_path_once() {
    let root = TempRoot::new("ingest-repeat");
    root.write("p/s1.jsonl", &prompt("2026-11-25T10:00:00.000Z"), None);
    let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
    let mut source = root.source(clock);
    source.cold_scan().expect("scan succeeds");

    let file = root.path.join("p/s1.jsonl");
    append_line(
        &file,
        &opus_line("2026-11-25T10:02:00.000Z", "msg_a", "end_turn"),
    );
    let count = source.read_changed(Provider::Claude, vec![file.clone(), file.clone(), file]);

    assert_eq!(count, 1);
    assert!(within(source.snapshot().today_usd, 4.0));
}

#[test]
fn ingest_changed_reads_a_file_written_after_the_cold_scan() {
    let root = TempRoot::new("ingest-new-file");
    root.write("p/s1.jsonl", &prompt("2026-11-25T10:00:00.000Z"), None);
    let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
    let mut source = root.source(clock);
    source.cold_scan().expect("scan succeeds");

    let content = format!(
        "{}\n{}",
        prompt("2026-11-25T10:01:00.000Z"),
        opus_line("2026-11-25T10:03:00.000Z", "msg_s9", "end_turn")
    );
    root.write("q/s9.jsonl", &content, None);
    let count = source.read_changed(Provider::Claude, vec![root.path.join("q/s9.jsonl")]);

    assert_eq!(count, 1);
    assert!(
        within(source.snapshot().today_usd, 4.0),
        "{:?}",
        source.snapshot().today_usd
    );
}

#[test]
fn ingest_changed_reads_a_main_file_before_its_subagent() {
    let root = TempRoot::new("ingest-order");
    let main = format!(
        "{}\n{}",
        prompt("2026-11-25T10:00:00.000Z"),
        opus_line("2026-11-25T10:01:00.000Z", "msg_m", "tool_use")
    );
    root.write("p/s1.jsonl", &main, None);
    root.write(
        "p/s1/subagents/a.jsonl",
        &assistant(
            "2026-11-25T10:30:00.000Z",
            "msg_s",
            "claude-opus-5-5",
            "end_turn",
            0,
            0,
        ),
        None,
    );
    let (_, clock) = movable_clock(utc("2026-11-25T10:35:00Z"));
    let mut source = root.source(clock);

    let count = source.read_changed(
        Provider::Claude,
        vec![
            root.path.join("p/s1/subagents/a.jsonl"),
            root.path.join("p/s1.jsonl"),
        ],
    );

    assert_eq!(count, 2);
    let snapshot = source.snapshot();
    assert_eq!(snapshot.rows.len(), 1);
    assert_eq!(snapshot.rows[0].running_since, None);
}
