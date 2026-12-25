use super::*;
use std::sync::Arc;
use std::sync::atomic::Ordering;

const CHECKPOINT_MODES: [&str; 5] = [
    "",
    "pragma wal_checkpoint(PASSIVE)",
    "pragma wal_checkpoint(FULL)",
    "pragma wal_checkpoint(RESTART)",
    "pragma wal_checkpoint(TRUNCATE)",
];

fn run_checkpoint(connection: &rusqlite::Connection, sql: &str) {
    if sql.is_empty() {
        return;
    }
    connection
        .query_row(sql, [], |_| Ok(()))
        .expect("the checkpoint runs");
}

fn polls_until_today(source: &mut DataSource<Utc>, expected: f64, limit: usize) -> bool {
    let timings = poll_timings(50);
    for _ in 0..limit {
        poll_agents(source, timings, &RealTime);
        if within(source.snapshot().today_usd, expected) {
            return true;
        }
    }
    false
}

fn snapshot_within(
    time: &ManualTime,
    rx: &Receiver<IslandSnapshot>,
    span: Duration,
    step: Duration,
    wanted: impl Fn(&IslandSnapshot) -> bool,
) -> Option<Duration> {
    let mut passed = Duration::ZERO;
    loop {
        if rx.try_iter().any(|snapshot| wanted(&snapshot)) {
            return Some(passed);
        }
        if passed >= span {
            return None;
        }
        time.run_for(step);
        passed += step;
    }
}

#[test]
fn every_opencode_commit_is_noticed_through_every_checkpoint_mode() {
    let root = TempRoot::new("opencode-poll-checkpoints");
    let db = opencode_db_in(&root);
    let writer = magic_island_agent_opencode::fixtures::create_fixture_db(&db, false);
    magic_island_agent_opencode::fixtures::insert_session(
        &writer,
        "s1",
        ms("2026-11-25T10:02:00Z"),
        None,
        ms("2026-11-25T10:02:00Z"),
    );
    let checkpointer = rusqlite::Connection::open(&db).expect("a third connection opens");
    let mut source = opencode_source(&root, &db, "2026-11-25T10:05:00Z");
    source.cold_scan().expect("the scan succeeds");
    let base = source.snapshot().today_usd;
    let mut missed = Vec::new();
    for n in 0..60_i64 {
        let mode = CHECKPOINT_MODES[(n as usize / 2) % CHECKPOINT_MODES.len()];
        let before_write = n % 2 == 0;
        if before_write {
            run_checkpoint(&checkpointer, mode);
        }
        numbered_answer(&writer, "s1", n);
        if !before_write {
            run_checkpoint(&checkpointer, mode);
        }
        let expected = base + 4.0 * (n + 1) as f64;
        if !polls_until_today(&mut source, expected, 3) {
            missed.push((n, mode, before_write));
        }
    }
    assert!(
        missed.is_empty(),
        "commits not noticed within 3 polls: {missed:?}"
    );
}

#[test]
fn a_late_t3_link_folds_on_a_poll_of_an_unchanged_opencode_database() {
    use crate::t3_source::fixtures::{Thread, create_t3_db, insert_link};
    let root = TempRoot::new("opencode-poll-late-link");
    root.write(
        "p/parent.jsonl",
        &format!(
            "{}\n{}",
            prompt("2026-11-25T10:00:00.000Z"),
            opus_line("2026-11-25T10:01:00.000Z", "msg_p", "tool_use")
        ),
        None,
    );
    let db = opencode_db_in(&root);
    let writer = magic_island_agent_opencode::fixtures::create_fixture_db(&db, false);
    let t3_path = root.path.join("statev2.sqlite");
    let t3 = create_t3_db(&t3_path);
    let mut source = opencode_source(&root, &db, "2026-11-25T10:05:00Z").with_t3(t3_path.clone());
    source.cold_scan().expect("the scan succeeds");
    let timings = poll_timings(50);
    magic_island_agent_opencode::fixtures::insert_session(
        &writer,
        "ses_kid",
        ms("2026-11-25T10:04:00Z"),
        None,
        ms("2026-11-25T10:04:00Z"),
    );
    numbered_answer(&writer, "ses_kid", 0);
    poll_agents(&mut source, timings, &RealTime);
    assert_eq!(source.snapshot().rows.len(), 2);
    insert_link(
        &t3,
        &Thread {
            thread: "t-parent",
            provider: "claudeAgent",
            native_id: Some("parent"),
        },
        &Thread {
            thread: "t-kid",
            provider: "opencode",
            native_id: Some("ses_kid"),
        },
        "2026-11-25T10:04:00.000Z",
    );
    assert!(source.polls_unchanged());

    poll_agents(&mut source, timings, &RealTime);

    let snapshot = source.snapshot();
    assert_eq!(snapshot.rows.len(), 1, "{:?}", snapshot.rows);
    assert_eq!(snapshot.rows[0].children.len(), 1, "{:?}", snapshot.rows[0]);
}

#[test]
fn a_quiet_opencode_poll_publishes_nothing_until_something_is_read() {
    let root = TempRoot::new("opencode-poll-no-rebuild");
    root.write(
        "p/s1.jsonl",
        &format!(
            "{}\n{}",
            prompt("2026-11-25T10:00:00.000Z"),
            opus_line("2026-11-25T10:01:00.000Z", "msg_a", "tool_use")
        ),
        None,
    );
    let db = opencode_db_in(&root);
    let writer = magic_island_agent_opencode::fixtures::create_fixture_db(&db, false);
    magic_island_agent_opencode::fixtures::insert_session(
        &writer,
        "s1",
        ms("2026-11-25T10:02:00Z"),
        Some(ms("2026-11-25T10:02:30Z")),
        ms("2026-11-25T10:02:30Z"),
    );
    let (seconds, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
    let mut source = root
        .source(clock)
        .with_agent(Arc::new(opencode_spec(db.clone())));
    source.cold_scan().expect("the scan succeeds");
    let timings = LoopTimings {
        between_snapshots: Duration::ZERO,
        idle_rebuild: Duration::from_secs(3_600),
        ..poll_timings(50)
    };
    let (events, snapshots, handle, time) = spawn_loop(source, timings);
    let initial = next_snapshot(&snapshots, Duration::from_secs(2));
    assert!(
        initial.rows.iter().any(|row| row.running_since.is_some()),
        "{:?}",
        initial.rows
    );

    seconds.store(utc("2026-11-25T10:20:00Z").timestamp(), Ordering::SeqCst);
    time.run_in_steps(Duration::from_millis(1_000), Duration::from_millis(50));
    expect_no_snapshot(&snapshots, &time);

    seconds.store(utc("2026-11-25T10:05:00Z").timestamp(), Ordering::SeqCst);
    numbered_answer(&writer, "s1", 0);
    let wanted = initial.today_usd + 4.0;
    let read = snapshot_within(
        &time,
        &snapshots,
        Duration::from_secs(4),
        Duration::from_millis(50),
        |snapshot| within(snapshot.today_usd, wanted),
    );
    drop(events);
    handle.join().expect("the loop thread ends");
    assert!(
        read.is_some(),
        "the answer written after the quiet window never reached the island within four seconds: \
         initial {initial:?}"
    );
}

#[test]
fn a_late_t3_link_read_by_a_quiet_poll_reaches_the_island() {
    use crate::t3_source::fixtures::{Thread, create_t3_db, insert_link};
    use magic_island_agent_opencode::fixtures::{
        answer_data, create_fixture_db, insert_answer, insert_session,
    };
    let root = TempRoot::new("late-link-published");
    root.write(
        "p/parent.jsonl",
        &format!(
            "{}\n{}",
            prompt("2026-11-25T10:00:00.000Z"),
            opus_line("2026-11-25T10:01:00.000Z", "msg_p", "tool_use")
        ),
        None,
    );
    let db = opencode_db_in(&root);
    let writer = create_fixture_db(&db, false);
    let t3_path = root.path.join("statev2.sqlite");
    let t3 = create_t3_db(&t3_path);
    let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
    let mut source = root
        .source(clock)
        .with_agent(Arc::new(opencode_spec(db.clone())))
        .with_t3(t3_path.clone());
    source.cold_scan().expect("the scan succeeds");
    let timings = LoopTimings {
        between_snapshots: Duration::ZERO,
        batch: Duration::from_millis(20),
        idle_rebuild: Duration::from_millis(10_000),
        poll: Duration::from_millis(50),
        link_wait: Duration::from_millis(5_000),
    };
    let (events, snapshots, handle, time) = spawn_loop(source, timings);
    let _ = next_snapshot(&snapshots, Duration::from_secs(2));
    insert_session(
        &writer,
        "ses_kid",
        ms("2026-11-25T10:04:00Z"),
        None,
        ms("2026-11-25T10:04:00Z"),
    );
    let at = ms("2026-11-25T10:04:30Z");
    insert_answer(
        &writer,
        "m_kid",
        "ses_kid",
        "assistant",
        at,
        at + 5,
        &answer_data(at, None, "claude-opus-5-5", 1_000, 0),
    );
    let two_rows = snapshot_within(
        &time,
        &snapshots,
        Duration::from_secs(3),
        Duration::from_millis(20),
        |snapshot| snapshot.rows.len() == 2,
    );
    assert!(
        two_rows.is_some(),
        "the new OpenCode session never showed as its own row"
    );
    insert_link(
        &t3,
        &Thread {
            thread: "t-parent",
            provider: "claudeAgent",
            native_id: Some("parent"),
        },
        &Thread {
            thread: "t-kid",
            provider: "opencode",
            native_id: Some("ses_kid"),
        },
        "2026-11-25T10:04:00.000Z",
    );
    let folded = snapshot_within(
        &time,
        &snapshots,
        Duration::from_secs(4),
        Duration::from_millis(20),
        |snapshot| snapshot.rows.len() == 1,
    );
    drop(events);
    handle.join().expect("the loop thread ends");
    assert!(
        folded.is_some_and(|after| after < Duration::from_secs(1)),
        "a late T3 link read by a quiet poll stayed off the island until the tick: {folded:?}"
    );
}
