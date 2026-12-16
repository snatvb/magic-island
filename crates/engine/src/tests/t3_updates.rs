use super::*;
use crate::t3_source::read_links;
use magic_island_agent_opencode::BUSY_TIMEOUT;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;

fn rows_by_cost(snapshot: &IslandSnapshot) -> Vec<(String, f64)> {
    snapshot
        .rows
        .iter()
        .map(|row| (row.name.clone(), row.cost_usd))
        .collect()
}

fn second_child_answer(connection: &rusqlite::Connection) {
    completed_opus_answer(
        connection,
        "m2",
        "ses_qwen",
        "2026-11-25T10:04:10Z",
        "2026-11-25T10:04:20Z",
    );
}

fn rollback_journal_t3(path: &Path) -> rusqlite::Connection {
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute_batch(
        "pragma journal_mode = delete;
             create table orchestration_v2_projection_subagents (thread_id text, child_thread_id text, provider text, origin text, updated_at text);
             create table orchestration_v2_projection_provider_threads (thread_id text primary key, provider text, driver text, payload_json text);",
    )
    .unwrap();
    db
}

fn lock_exclusively(db: &rusqlite::Connection) {
    db.execute_batch(
        "begin exclusive; insert into orchestration_v2_projection_subagents values ('x', 'y', 'z', 'app_owned', 'w');",
    )
    .unwrap();
}

fn one_locked_read(path: &Path) -> Duration {
    let started = Instant::now();
    let outcome = read_links(path, utc("2026-11-23T00:00:00Z"), BUSY_TIMEOUT);
    assert!(outcome.is_err());
    started.elapsed()
}

fn opencode_thread(
    thread: &'static str,
    id: &'static str,
) -> crate::t3_source::fixtures::Thread<'static> {
    crate::t3_source::fixtures::Thread {
        thread,
        provider: "opencode",
        native_id: Some(id),
    }
}

fn link_qwen_to_parent_in(db: &rusqlite::Connection) {
    crate::t3_source::fixtures::insert_link(
        db,
        &claude_thread("t-parent", "parent"),
        &opencode_thread("t-qwen", "ses_qwen"),
        "2026-11-25T10:02:00.000Z",
    );
}

fn timed_parent_update(
    fixture: &LinkedFixture,
    events: &Sender<DataEvent>,
    snapshots: &Receiver<IslandSnapshot>,
    time: &ManualTime,
    message: &str,
) -> Duration {
    append_line(
        &fixture.root.path.join("p/parent.jsonl"),
        &opus_line("2026-11-25T10:04:30.000Z", message, "end_turn"),
    );
    let sent = Instant::now();
    events
        .send(changed(vec![fixture.root.path.join("p/parent.jsonl")]))
        .unwrap();
    time.run_for(Duration::from_millis(20));
    let _ = next_snapshot(snapshots, Duration::from_secs(6));
    sent.elapsed()
}

#[test]
fn a_link_written_after_the_child_appeared_folds_on_the_childs_next_update() {
    let (fixture, connection) = linked_source_without_the_child("t3-late-link");
    let mut source = linked_source(&fixture);
    source.cold_scan().expect("the scan succeeds");
    let (events, snapshots, handle, time) = spawn_loop(source, loop_timings(20, 60_000));
    assert_eq!(
        next_snapshot(&snapshots, Duration::from_secs(2)).rows.len(),
        1
    );
    add_the_child(&connection);
    events
        .send(DataEvent::Changed {
            provider: Provider::OpenCode,
            paths: Vec::new(),
        })
        .unwrap();
    time.run_for(Duration::from_millis(20));
    assert_eq!(
        next_snapshot(&snapshots, Duration::from_secs(2)).rows.len(),
        2
    );

    link_qwen_to_parent(&fixture.t3);
    second_child_answer(&connection);
    events
        .send(DataEvent::Changed {
            provider: Provider::OpenCode,
            paths: Vec::new(),
        })
        .unwrap();
    time.run_for(Duration::from_millis(20));

    let next = next_snapshot(&snapshots, Duration::from_secs(2));
    drop(events);
    handle.join().expect("the loop thread ends");
    assert_eq!(next.rows.len(), 1, "{:?}", rows_by_cost(&next));
    assert_eq!(next.rows[0].name, "parent");
    assert!(
        within(next.rows[0].cost_usd, 12.0),
        "{:?}",
        rows_by_cost(&next)
    );
}

#[test]
fn a_new_session_in_a_maintenance_update_reads_t3_once() {
    let (fixture, connection) = linked_source_without_the_child("t3-read-once");
    let t3 = rollback_journal_t3(&fixture.t3);
    let mut source = linked_source(&fixture);
    source.cold_scan().expect("the scan succeeds");
    lock_exclusively(&t3);
    let one_read = one_locked_read(&fixture.t3);
    let maintenance = Arc::new(AtomicUsize::new(0));
    let (events, snapshots, handle, time) =
        spawn_loop_counting(source, loop_timings(400, 300), Arc::clone(&maintenance));
    let _ = next_snapshot(&snapshots, Duration::from_secs(2));
    time.run_for(Duration::from_millis(300));
    let before = maintenance_count(&maintenance);
    assert_eq!(before, 1, "the idle maintenance did not run");

    add_the_child(&connection);
    let sent = Instant::now();
    events
        .send(DataEvent::Changed {
            provider: Provider::OpenCode,
            paths: Vec::new(),
        })
        .unwrap();
    time.run_for(Duration::from_millis(400));
    let _ = next_snapshot(&snapshots, Duration::from_secs(6));
    let took = sent.elapsed();
    let after = maintenance_count(&maintenance);

    t3.execute_batch("rollback").unwrap();
    drop(events);
    handle.join().expect("the loop thread ends");
    assert_eq!(after, before + 1);
    assert!(
        took < one_read * 3 / 2,
        "two T3 reads in one update: {} ms, one read {} ms",
        took.as_millis(),
        one_read.as_millis()
    );
}

#[test]
fn an_unlinked_session_stops_reading_t3_after_the_link_wait() {
    let (fixture, connection) = linked_source_without_the_child("t3-link-wait");
    let mut source = linked_source(&fixture);
    source.cold_scan().expect("the scan succeeds");
    let timings = LoopTimings {
        link_wait: Duration::from_millis(200),
        ..loop_timings(20, 60_000)
    };
    let (events, snapshots, handle, time) = spawn_loop(source, timings);
    assert_eq!(
        next_snapshot(&snapshots, Duration::from_secs(2)).rows.len(),
        1
    );
    add_the_child(&connection);
    events
        .send(DataEvent::Changed {
            provider: Provider::OpenCode,
            paths: Vec::new(),
        })
        .unwrap();
    time.run_for(Duration::from_millis(20));
    assert_eq!(
        next_snapshot(&snapshots, Duration::from_secs(2)).rows.len(),
        2
    );
    time.run_for(Duration::from_millis(400));

    link_qwen_to_parent(&fixture.t3);
    second_child_answer(&connection);
    events
        .send(DataEvent::Changed {
            provider: Provider::OpenCode,
            paths: Vec::new(),
        })
        .unwrap();
    time.run_for(Duration::from_millis(20));

    let next = next_snapshot(&snapshots, Duration::from_secs(2));
    drop(events);
    handle.join().expect("the loop thread ends");
    assert_eq!(next.rows.len(), 2, "{:?}", rows_by_cost(&next));
}

#[test]
fn a_late_link_folds_the_child_when_the_t3_file_already_exists() {
    let (fixture, connection) = linked_source_without_the_child("t3-late-existing");
    let db = crate::t3_source::fixtures::create_t3_db(&fixture.t3);
    let mut source = linked_source(&fixture);
    source.cold_scan().expect("the scan succeeds");
    let (events, snapshots, handle, time) = spawn_loop(source, loop_timings(20, 60_000));
    assert_eq!(
        next_snapshot(&snapshots, Duration::from_secs(2)).rows.len(),
        1
    );
    add_the_child(&connection);
    events
        .send(DataEvent::Changed {
            provider: Provider::OpenCode,
            paths: Vec::new(),
        })
        .unwrap();
    time.run_for(Duration::from_millis(20));
    assert_eq!(
        next_snapshot(&snapshots, Duration::from_secs(2)).rows.len(),
        2
    );

    link_qwen_to_parent_in(&db);
    second_child_answer(&connection);
    events
        .send(DataEvent::Changed {
            provider: Provider::OpenCode,
            paths: Vec::new(),
        })
        .unwrap();
    time.run_for(Duration::from_millis(20));

    let next = next_snapshot(&snapshots, Duration::from_secs(2));
    drop(events);
    handle.join().expect("the loop thread ends");
    assert_eq!(next.rows.len(), 1, "{:?}", rows_by_cost(&next));
}

#[test]
fn a_linked_child_stops_t3_reads_at_once() {
    let (fixture, connection) = linked_source_without_the_child("t3-linked-stops");
    let t3 = rollback_journal_t3(&fixture.t3);
    link_qwen_to_parent_in(&t3);
    let mut source = linked_source(&fixture);
    source.cold_scan().expect("the scan succeeds");
    let (events, snapshots, handle, time) = spawn_loop(source, loop_timings(20, 60_000));
    let _ = next_snapshot(&snapshots, Duration::from_secs(2));
    add_the_child(&connection);
    events
        .send(DataEvent::Changed {
            provider: Provider::OpenCode,
            paths: Vec::new(),
        })
        .unwrap();
    time.run_for(Duration::from_millis(20));
    let folded = next_snapshot(&snapshots, Duration::from_secs(2));
    assert_eq!(folded.rows.len(), 1, "{:?}", rows_by_cost(&folded));

    lock_exclusively(&t3);
    let next = timed_parent_update(&fixture, &events, &snapshots, &time, "msg_after_link");
    t3.execute_batch("rollback").unwrap();
    drop(events);
    handle.join().expect("the loop thread ends");
    assert!(next < Duration::from_millis(500), "{next:?}");
}

#[test]
fn a_locked_t3_costs_one_busy_wait_not_one_per_update() {
    let (fixture, connection) = linked_source_without_the_child("t3-locked-once");
    let t3 = rollback_journal_t3(&fixture.t3);
    let mut source = linked_source(&fixture);
    source.cold_scan().expect("the scan succeeds");
    let (events, snapshots, handle, time) = spawn_loop(source, loop_timings(20, 60_000));
    let _ = next_snapshot(&snapshots, Duration::from_secs(2));
    lock_exclusively(&t3);

    add_the_child(&connection);
    let appeared = Instant::now();
    events
        .send(DataEvent::Changed {
            provider: Provider::OpenCode,
            paths: Vec::new(),
        })
        .unwrap();
    time.run_for(Duration::from_millis(20));
    let _ = next_snapshot(&snapshots, Duration::from_secs(6));
    let first = appeared.elapsed();
    let later = timed_parent_update(&fixture, &events, &snapshots, &time, "msg_later");

    t3.execute_batch("rollback").unwrap();
    drop(events);
    handle.join().expect("the loop thread ends");
    assert!(first >= Duration::from_millis(900), "{first:?}");
    assert!(later < Duration::from_millis(500), "{later:?}");
}
