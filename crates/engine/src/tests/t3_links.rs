use super::*;

#[test]
fn a_cold_scan_folds_a_t3_child_into_its_parent_row() {
    let fixture = linked_fixture("t3-scan");
    link_qwen_to_parent(&fixture.t3);
    let mut source = linked_source(&fixture);

    source.cold_scan().expect("the scan succeeds");

    assert_one_folded_row(&source.snapshot());
}

#[test]
fn the_maintenance_tick_reads_t3_links_made_after_the_start() {
    let fixture = linked_fixture("t3-maintenance");
    let mut source = linked_source(&fixture);
    source.cold_scan().expect("the scan succeeds");
    let (events, snapshots, handle, time) = spawn_loop(source, loop_timings(50, 100));
    let initial = next_snapshot(&snapshots, Duration::from_secs(2));
    assert_eq!(initial.rows.len(), 2, "{:?}", initial.rows);

    link_qwen_to_parent(&fixture.t3);
    time.run_for(Duration::from_millis(100));

    assert_one_folded_row(&next_snapshot(&snapshots, Duration::from_secs(3)));
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn an_unreadable_t3_database_keeps_the_links_and_a_missing_one_drops_them() {
    let fixture = linked_fixture("t3-broken");
    link_qwen_to_parent(&fixture.t3);
    let mut source = linked_source(&fixture);
    source.cold_scan().expect("the scan succeeds");
    assert_one_folded_row(&source.snapshot());

    fs::write(&fixture.t3, "not a database").unwrap();
    source.read_t3();
    assert_one_folded_row(&source.snapshot());

    fs::remove_file(&fixture.t3).unwrap();
    source.read_t3();
    assert_eq!(source.snapshot().rows.len(), 2);
}

#[test]
fn rereading_the_same_links_does_not_grow_them() {
    let fixture = linked_fixture("t3-reread");
    link_qwen_to_parent(&fixture.t3);
    let mut source = linked_source(&fixture);
    source.cold_scan().expect("the scan succeeds");
    for _ in 0..5 {
        source.read_t3();
    }
    let kept = source.t3.as_ref().map_or(0, |part| part.links.len());
    assert_eq!(kept, 1);
}

#[test]
fn a_link_updated_inside_the_seven_days_is_used() {
    use crate::t3_source::fixtures::{Thread, create_t3_db, insert_link};
    let fixture = linked_fixture("t3-old-link");
    let connection = create_t3_db(&fixture.t3);
    insert_link(
        &connection,
        &Thread {
            thread: "t-parent",
            provider: "claudeAgent",
            native_id: Some("parent"),
        },
        &Thread {
            thread: "t-qwen",
            provider: "opencode",
            native_id: Some("ses_qwen"),
        },
        "2026-11-22T23:59:59.999Z",
    );
    drop(connection);
    let mut source = linked_source(&fixture);
    source.cold_scan().expect("the scan succeeds");
    assert_one_folded_row(&source.snapshot());
}

#[test]
fn a_new_child_folds_in_the_same_update_that_brings_it() {
    let (fixture, connection) = linked_source_without_the_child("t3-new-child");
    let mut source = linked_source(&fixture);
    source.cold_scan().expect("the scan succeeds");
    let (events, snapshots, handle, time) = spawn_loop(source, loop_timings(20, 60_000));
    assert_eq!(
        next_snapshot(&snapshots, Duration::from_secs(2)).rows.len(),
        1
    );

    link_qwen_to_parent(&fixture.t3);
    add_the_child(&connection);
    events
        .send(DataEvent::Changed {
            provider: Provider::OpenCode,
            paths: Vec::new(),
        })
        .unwrap();
    time.run_for(Duration::from_millis(20));

    assert_one_folded_row(&next_snapshot(&snapshots, Duration::from_secs(2)));
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn an_update_without_a_new_session_does_not_read_the_links() {
    let fixture = linked_fixture("t3-no-new-session");
    let mut source = linked_source(&fixture);
    source.cold_scan().expect("the scan succeeds");
    let (events, snapshots, handle, time) = spawn_loop(source, loop_timings(20, 60_000));
    assert_eq!(
        next_snapshot(&snapshots, Duration::from_secs(2)).rows.len(),
        2
    );

    link_qwen_to_parent(&fixture.t3);
    append_line(
        &fixture.root.path.join("p/parent.jsonl"),
        &opus_line("2026-11-25T10:04:30.000Z", "msg_q", "end_turn"),
    );
    events
        .send(changed(vec![fixture.root.path.join("p/parent.jsonl")]))
        .unwrap();
    time.run_for(Duration::from_millis(20));

    let after = next_snapshot(&snapshots, Duration::from_secs(2));
    assert_eq!(after.rows.len(), 2, "{:?}", after.rows);
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn a_new_claude_child_from_files_folds_in_the_same_update() {
    let fixture = linked_fixture("t3-claude-kid");
    let db = crate::t3_source::fixtures::create_t3_db(&fixture.t3);
    let mut source = linked_source(&fixture);
    source.cold_scan().expect("the scan succeeds");
    let (events, snapshots, handle, time) = spawn_loop(source, loop_timings(20, 60_000));
    assert_eq!(
        next_snapshot(&snapshots, Duration::from_secs(2)).rows.len(),
        2
    );

    crate::t3_source::fixtures::insert_link(
        &db,
        &claude_thread("t-parent", "parent"),
        &claude_thread("t-kid", "kid"),
        "2026-11-25T10:02:00.000Z",
    );
    drop(db);
    fixture.root.write(
        "p/kid.jsonl",
        &format!(
            "{}\n{}",
            prompt("2026-11-25T10:02:00.000Z"),
            opus_line("2026-11-25T10:03:00.000Z", "msg_k", "end_turn")
        ),
        None,
    );
    events
        .send(changed(vec![fixture.root.path.join("p/kid.jsonl")]))
        .unwrap();
    time.run_for(Duration::from_millis(20));

    let after = next_snapshot(&snapshots, Duration::from_secs(2));
    assert_eq!(after.rows.len(), 2, "{:?}", after.rows);
    assert!(
        after.rows.iter().all(|row| row.name != "kid"),
        "{:?}",
        after.rows
    );
    drop(events);
    handle.join().expect("the loop thread ends");
}
