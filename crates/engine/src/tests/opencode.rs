use super::*;

#[test]
fn a_cold_scan_reads_an_opencode_database_into_the_snapshot() {
    let root = TempRoot::new("opencode-scan");
    let db = opencode_db_in(&root);
    let connection = magic_island_agent_opencode::fixtures::create_fixture_db(&db, true);
    magic_island_agent_opencode::fixtures::insert_session(
        &connection,
        "s1",
        ms("2026-11-25T10:00:00Z"),
        Some(ms("2026-11-25T10:02:00Z")),
        ms("2026-11-25T10:05:00Z"),
    );
    completed_opus_answer(
        &connection,
        "m1",
        "s1",
        "2026-11-25T10:00:00Z",
        "2026-11-25T10:01:00Z",
    );
    drop(connection);
    let mut source = opencode_source(&root, &db, "2026-11-25T10:05:00Z");

    source.cold_scan().expect("the scan succeeds");

    let snapshot = source.snapshot();
    let row = snapshot
        .rows
        .iter()
        .find(|row| row.provider == Provider::OpenCode)
        .expect("the opencode session shows up");
    assert_eq!(row.name, "Fix the build");
    assert_eq!(row.running_since, None);
    assert!(within(row.cost_usd, 4.0), "{:?}", row.cost_usd);
    assert!(within(snapshot.today_usd, 4.0), "{:?}", snapshot.today_usd);
}

#[test]
fn an_opencode_change_event_brings_a_new_answer_into_the_snapshot() {
    let root = TempRoot::new("opencode-loop");
    let db = opencode_db_in(&root);
    let connection = magic_island_agent_opencode::fixtures::create_fixture_db(&db, true);
    let mut source = opencode_source(&root, &db, "2026-11-25T10:05:00Z");
    source.cold_scan().expect("the scan succeeds");
    let (events, snapshots, handle, time) = spawn_loop(source, loop_timings(50, 10_000));
    let initial = next_snapshot(&snapshots, Duration::from_secs(2));
    assert!(initial.rows.is_empty(), "{:?}", initial.rows);

    magic_island_agent_opencode::fixtures::insert_session(
        &connection,
        "s1",
        ms("2026-11-25T10:00:00Z"),
        None,
        ms("2026-11-25T10:04:00Z"),
    );
    completed_opus_answer(
        &connection,
        "m1",
        "s1",
        "2026-11-25T10:04:00Z",
        "2026-11-25T10:04:30Z",
    );
    events
        .send(DataEvent::Changed {
            provider: Provider::OpenCode,
            paths: Vec::new(),
        })
        .unwrap();
    time.run_for(Duration::from_millis(50));

    let updated = next_snapshot(&snapshots, Duration::from_secs(2));
    assert_eq!(updated.rows.len(), 1, "{:?}", updated.rows);
    assert_eq!(updated.rows[0].name, "Fix the build");
    assert!(within(updated.today_usd, 4.0), "{:?}", updated.today_usd);
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn the_maintenance_tick_reads_the_opencode_database_without_events() {
    let root = TempRoot::new("opencode-maintenance");
    let db = opencode_db_in(&root);
    let connection = magic_island_agent_opencode::fixtures::create_fixture_db(&db, true);
    let mut source = opencode_source(&root, &db, "2026-11-25T10:05:00Z");
    source.cold_scan().expect("the scan succeeds");
    let (events, snapshots, handle, time) = spawn_loop(source, loop_timings(50, 100));
    let initial = next_snapshot(&snapshots, Duration::from_secs(2));
    assert!(initial.rows.is_empty(), "{:?}", initial.rows);

    magic_island_agent_opencode::fixtures::insert_session(
        &connection,
        "s1",
        ms("2026-11-25T10:00:00Z"),
        Some(ms("2026-11-25T10:03:00Z")),
        ms("2026-11-25T10:03:00Z"),
    );
    completed_opus_answer(
        &connection,
        "m1",
        "s1",
        "2026-11-25T10:03:00Z",
        "2026-11-25T10:03:30Z",
    );
    time.run_for(Duration::from_millis(100));

    let updated = next_snapshot(&snapshots, Duration::from_secs(3));
    assert!(within(updated.today_usd, 4.0), "{:?}", updated.today_usd);
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn a_running_agent_pulls_a_new_opencode_answer_in_without_an_event() {
    let root = TempRoot::new("opencode-poll-answer");
    root.write(
        "p/s1.jsonl",
        &format!(
            "{}\n{}",
            prompt("2026-11-25T10:00:00.000Z"),
            opus_line("2026-11-25T10:01:00.000Z", "msg_m", "tool_use")
        ),
        None,
    );
    let db = opencode_db_in(&root);
    let connection = magic_island_agent_opencode::fixtures::create_fixture_db(&db, true);
    let mut source = opencode_source(&root, &db, "2026-11-25T10:05:00Z");
    source.cold_scan().expect("the scan succeeds");
    let (events, snapshots, handle, time) = spawn_loop(source, poll_timings(50));

    let initial = next_snapshot(&snapshots, Duration::from_secs(2));
    assert_eq!(initial.rows.len(), 1, "{:?}", initial.rows);
    assert_eq!(
        initial.rows[0].running_since,
        Some(utc("2026-11-25T10:00:00Z"))
    );

    magic_island_agent_opencode::fixtures::insert_session(
        &connection,
        "s1",
        ms("2026-11-25T10:04:00Z"),
        Some(ms("2026-11-25T10:04:30Z")),
        ms("2026-11-25T10:04:30Z"),
    );
    completed_opus_answer(
        &connection,
        "m1",
        "s1",
        "2026-11-25T10:04:00Z",
        "2026-11-25T10:04:30Z",
    );

    let updated =
        next_matching_snapshot(&snapshots, &time, Duration::from_millis(50), |snapshot| {
            within(snapshot.today_usd, 8.0)
        });
    assert_eq!(updated.rows.len(), 2, "{:?}", updated.rows);
    assert!(within(updated.today_usd, 8.0), "{:?}", updated.today_usd);
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn an_opencode_session_going_idle_shows_in_the_snapshot_without_an_event() {
    let root = TempRoot::new("opencode-poll-idle");
    let db = opencode_db_in(&root);
    let connection = magic_island_agent_opencode::fixtures::create_fixture_db(&db, true);
    magic_island_agent_opencode::fixtures::insert_session(
        &connection,
        "s1",
        ms("2026-11-25T10:00:00Z"),
        None,
        ms("2026-11-25T10:00:30Z"),
    );
    completed_opus_answer(
        &connection,
        "m1",
        "s1",
        "2026-11-25T10:00:00Z",
        "2026-11-25T10:00:30Z",
    );
    let mut source = opencode_source(&root, &db, "2026-11-25T10:04:00Z");
    source.cold_scan().expect("the scan succeeds");
    let (events, snapshots, handle, time) = spawn_loop(source, poll_timings(50));

    let initial = next_snapshot(&snapshots, Duration::from_secs(2));
    assert_eq!(initial.rows.len(), 1, "{:?}", initial.rows);
    assert_eq!(
        initial.rows[0].running_since,
        Some(utc("2026-11-25T10:00:00Z"))
    );

    connection
        .execute(
            "update session_v2 set time_idle = ?1, time_updated = ?1 where id = 's1'",
            rusqlite::params![ms("2026-11-25T10:05:00Z")],
        )
        .expect("the session goes idle");

    let settled = time.keep_pace_until_received(&snapshots, Duration::from_millis(50));
    assert_eq!(settled.rows[0].running_since, None, "{:?}", settled.rows);
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn an_idle_island_never_reads_the_opencode_database() {
    let root = TempRoot::new("opencode-poll-quiet");
    root.write(
        "p/s1.jsonl",
        &format!(
            "{}\n{}",
            prompt("2026-11-25T10:00:00.000Z"),
            opus_line("2026-11-25T10:01:00.000Z", "msg_a", "end_turn")
        ),
        None,
    );
    let db = opencode_db_in(&root);
    let connection = magic_island_agent_opencode::fixtures::create_fixture_db(&db, true);
    connection
        .execute_batch("pragma journal_mode = delete")
        .expect("the journal switches to delete");
    magic_island_agent_opencode::fixtures::insert_session(
        &connection,
        "s1",
        ms("2026-11-25T10:00:00Z"),
        Some(ms("2026-11-25T10:01:00Z")),
        ms("2026-11-25T10:01:00Z"),
    );
    completed_opus_answer(
        &connection,
        "m1",
        "s1",
        "2026-11-25T10:00:00Z",
        "2026-11-25T10:01:00Z",
    );
    let mut source = opencode_source(&root, &db, "2026-11-25T10:05:00Z");
    source.cold_scan().expect("the scan succeeds");
    let (events, snapshots, handle, time) = spawn_loop(source, poll_timings(50));

    let initial = next_snapshot(&snapshots, Duration::from_secs(2));
    assert!(within(initial.today_usd, 8.0), "{:?}", initial.today_usd);
    assert!(
        initial.rows.iter().all(|row| row.running_since.is_none()),
        "{:?}",
        initial.rows
    );

    connection
        .execute_batch("begin exclusive")
        .expect("the write lock holds");
    let locked = Instant::now();
    time.run_in_steps(Duration::from_millis(400), Duration::from_millis(50));

    let file = root.path.join("p/s1.jsonl");
    append_line(
        &file,
        &opus_line("2026-11-25T10:03:00.000Z", "msg_b", "end_turn"),
    );
    events.send(changed(vec![file])).unwrap();
    time.run_for(Duration::from_millis(20));
    let updated = next_snapshot(&snapshots, Duration::from_secs(3));
    let took = locked.elapsed();

    connection
        .execute_batch("commit;")
        .expect("the writer commits");
    drop(events);
    handle.join().expect("the loop thread ends");
    assert!(within(updated.today_usd, 12.0), "{:?}", updated.today_usd);
    assert!(
        took < Duration::from_millis(500),
        "the idle loop waited on the locked database: {took:?}"
    );
}

#[test]
fn an_opencode_database_created_after_the_island_started_is_read() {
    let root = TempRoot::new("opencode-late-db");
    let db = opencode_db_in(&root);
    let mut source = opencode_source(&root, &db, "2026-11-25T10:05:00Z");
    source.cold_scan().expect("the scan succeeds");
    assert!(within(source.snapshot().today_usd, 0.0));

    let connection = magic_island_agent_opencode::fixtures::create_fixture_db(&db, true);
    magic_island_agent_opencode::fixtures::insert_session(
        &connection,
        "s1",
        ms("2026-11-25T10:00:00Z"),
        None,
        ms("2026-11-25T10:04:00Z"),
    );
    completed_opus_answer(
        &connection,
        "m1",
        "s1",
        "2026-11-25T10:04:00Z",
        "2026-11-25T10:04:30Z",
    );
    for _ in 0..3 {
        source.read_all_agents();
    }

    assert!(
        within(source.snapshot().today_usd, 4.0),
        "OpenCode installed while the island runs is never shown: today = {:?}",
        source.snapshot().today_usd
    );
}

#[test]
fn a_week_read_that_fails_on_a_lock_keeps_the_opencode_data_already_shown() {
    let root = TempRoot::new("opencode-week-lock");
    let db = opencode_db_in(&root);
    let connection = magic_island_agent_opencode::fixtures::create_fixture_db(&db, true);
    connection
        .execute_batch("pragma journal_mode = delete")
        .expect("the journal switches to delete");
    magic_island_agent_opencode::fixtures::insert_session(
        &connection,
        "s1",
        ms("2026-11-25T10:00:00Z"),
        Some(ms("2026-11-25T10:01:00Z")),
        ms("2026-11-25T10:01:00Z"),
    );
    completed_opus_answer(
        &connection,
        "m1",
        "s1",
        "2026-11-25T10:00:00Z",
        "2026-11-25T10:01:00Z",
    );
    let mut source = opencode_source(&root, &db, "2026-11-25T10:05:00Z");
    source.cold_scan().expect("the scan succeeds");
    assert!(within(source.snapshot().today_usd, 4.0));

    connection
        .execute_batch("begin exclusive")
        .expect("the write lock holds");
    source.cold_scan().expect("the scan succeeds");
    connection
        .execute_batch("commit;")
        .expect("the writer commits");

    assert!(
        within(source.snapshot().today_usd, 4.0),
        "a failed week read emptied the OpenCode sessions: today = {:?}",
        source.snapshot().today_usd
    );
}

#[test]
fn opencode_data_resumes_after_a_lock_longer_than_the_busy_timeout() {
    let root = TempRoot::new("opencode-resume");
    let db = opencode_db_in(&root);
    let connection = magic_island_agent_opencode::fixtures::create_fixture_db(&db, true);
    connection
        .execute_batch("pragma journal_mode = delete")
        .expect("the journal switches to delete");
    magic_island_agent_opencode::fixtures::insert_session(
        &connection,
        "s1",
        ms("2026-11-25T10:00:00Z"),
        Some(ms("2026-11-25T10:01:00Z")),
        ms("2026-11-25T10:01:00Z"),
    );
    completed_opus_answer(
        &connection,
        "m1",
        "s1",
        "2026-11-25T10:00:00Z",
        "2026-11-25T10:01:00Z",
    );
    let mut source = opencode_source(&root, &db, "2026-11-25T10:05:00Z");
    source.cold_scan().expect("the scan succeeds");
    assert!(within(source.snapshot().today_usd, 4.0));

    connection
        .execute_batch("begin exclusive")
        .expect("the write lock holds");
    source.read_all_agents();
    connection
        .execute_batch("commit;")
        .expect("the writer commits");
    completed_opus_answer(
        &connection,
        "m2",
        "s1",
        "2026-11-25T10:04:00Z",
        "2026-11-25T10:04:30Z",
    );
    for _ in 0..3 {
        source.read_all_agents();
    }

    assert!(
        within(source.snapshot().today_usd, 8.0),
        "after one failed read the island never reads OpenCode again: today = {:?}",
        source.snapshot().today_usd
    );
}
