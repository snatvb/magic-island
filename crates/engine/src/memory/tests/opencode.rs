use crate::backfill::receive_thread_backfill;
use crate::tests::*;
use crate::*;
use chrono::TimeDelta;
use magic_island_agent_opencode::OpenCodeSpec;
use magic_island_domain::period::memory_floor;
use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc;

fn opencode_midnight(name: &str, finished: &str, read_at: &str) {
    let root = TempRoot::new(name);
    let db = opencode_db_in(&root);
    let connection = magic_island_agent_opencode::fixtures::create_fixture_db(&db, true);
    magic_island_agent_opencode::fixtures::insert_session(
        &connection,
        "s1",
        ms("2026-11-29T23:00:00Z"),
        None,
        ms("2026-11-29T23:00:00Z"),
    );
    completed_opus_answer(
        &connection,
        "m1",
        "s1",
        "2026-11-29T23:00:00Z",
        "2026-11-29T23:01:00Z",
    );
    let evening = utc("2026-11-29T23:59:00Z");
    let (seconds, clock) = movable_clock(evening);
    let mut source = root
        .source(clock)
        .with_agent(Arc::new(OpenCodeSpec::new(db.clone())))
        .with_ledger(LedgerConfig {
            path: None,
            ledger: filled_ledger(
                &Utc,
                day_of("2026-10-20T00:00:00Z"),
                day_of("2026-11-23T00:00:00Z"),
                &[],
            ),
            memory_since: memory_floor(evening, &Utc),
        });
    source.cold_scan().expect("the scan succeeds");

    completed_opus_answer(&connection, "m2", "s1", "2026-11-29T23:59:40Z", finished);
    seconds.store(utc(read_at).timestamp(), Ordering::SeqCst);
    source.read_all_agents();
    seconds.store(utc("2026-11-30T00:31:00Z").timestamp(), Ordering::SeqCst);
    source.maintain_ledger();

    let now = utc("2026-11-30T00:31:00Z");
    let expected = month_truth(&root.path, Some(&db), &Utc, now);
    let month = source.snapshot().month_usd.expect("the month is known");
    assert!(
        within(month, expected),
        "Sunday was captured without the answer read after midnight: month {month} vs truth {expected}"
    );
}

#[test]
fn an_opencode_answer_finished_after_midnight_stays_in_sunday() {
    opencode_midnight(
        "oc-midnight",
        "2026-11-30T00:00:20Z",
        "2026-11-30T00:00:30Z",
    );
}

#[test]
fn an_opencode_answer_read_before_midnight_stays_in_sunday() {
    opencode_midnight(
        "oc-midnight-control",
        "2026-11-29T23:59:50Z",
        "2026-11-29T23:59:55Z",
    );
}

fn opencode_lock(name: &str, locked: bool) {
    let root = TempRoot::new(name);
    let db = opencode_db_in(&root);
    let connection = magic_island_agent_opencode::fixtures::create_fixture_db(&db, true);
    connection
        .execute_batch("pragma journal_mode = delete")
        .expect("the journal switches to delete");
    magic_island_agent_opencode::fixtures::insert_session(
        &connection,
        "s1",
        ms("2026-11-22T10:00:00Z"),
        Some(ms("2026-11-22T10:02:00Z")),
        ms("2026-11-22T10:02:00Z"),
    );
    completed_opus_answer(
        &connection,
        "m1",
        "s1",
        "2026-11-22T10:00:00Z",
        "2026-11-22T10:01:00Z",
    );
    let now = utc("2026-12-02T12:00:00Z");
    let (_, clock) = movable_clock(now);
    let mut source = root
        .source(clock)
        .with_agent(Arc::new(OpenCodeSpec::new(db.clone())))
        .with_ledger(LedgerConfig {
            path: None,
            ledger: filled_ledger(
                &Utc,
                day_of("2026-11-03T00:00:00Z"),
                day_of("2026-11-30T00:00:00Z"),
                &[day_of("2026-11-22T00:00:00Z")],
            ),
            memory_since: memory_floor(now, &Utc),
        });
    source.cold_scan().expect("the scan succeeds");
    if locked {
        connection
            .execute_batch("begin exclusive")
            .expect("the write lock holds");
    }
    source.run_ledger_backfill_sync();
    if locked {
        connection
            .execute_batch("commit;")
            .expect("the writer commits");
    }
    source.run_ledger_backfill_sync();

    let expected = month_truth(&root.path, Some(&db), &Utc, now);
    assert!(within(expected, 4.0), "{expected}");
    let month = source.snapshot().month_usd;
    assert!(
        month.is_none_or(|usd| within(usd, expected)),
        "the locked read became a final day: month {month:?} vs truth {expected}"
    );
    assert!(month.is_some(), "the month stays unknown");
}

#[test]
fn a_backfill_during_an_opencode_lock_is_not_stored_as_final() {
    opencode_lock("oc-lock", true);
}

#[test]
fn a_backfill_without_an_opencode_lock_reads_opencode() {
    opencode_lock("oc-lock-control", false);
}

fn locked_opencode_db(root: &TempRoot) -> (PathBuf, rusqlite::Connection) {
    let db = root.path.join("opencode.db");
    let connection = magic_island_agent_opencode::fixtures::create_fixture_db(&db, false);
    connection
        .execute_batch("pragma journal_mode = delete;")
        .expect("rollback journal");
    let at = ms("2026-11-22T10:00:00Z");
    magic_island_agent_opencode::fixtures::insert_session(
        &connection,
        "ses_far",
        at,
        Some(at + 60_000),
        at + 60_000,
    );
    magic_island_agent_opencode::fixtures::insert_answer(
        &connection,
        "m_far",
        "ses_far",
        "assistant",
        at,
        at + 1_000,
        &magic_island_agent_opencode::fixtures::answer_data(
            at,
            Some(at + 1_000),
            "claude-opus-5-5",
            1_000_000,
            0,
        ),
    );
    (db, connection)
}

fn month_with_opencode(root: &TempRoot, db: &Path) -> DataSource<Utc> {
    let now = utc("2026-12-02T12:00:00Z");
    let (_, clock) = movable_clock(now);
    let mut source = root
        .source(clock)
        .with_agent(Arc::new(OpenCodeSpec::new(db.to_path_buf())))
        .with_ledger(LedgerConfig {
            path: None,
            ledger: preseeded_ledger(now, &[far_day()]),
            memory_since: memory_floor(now, &Utc),
        });
    source.cold_scan().expect("the scan succeeds");
    source
}

#[test]
fn a_locked_opencode_db_during_the_backfill_is_retried_later() {
    let free = TempRoot::new("oc-free");
    let (free_db, free_connection) = locked_opencode_db(&free);
    drop(free_connection);
    let mut control = month_with_opencode(&free, &free_db);
    control.run_ledger_backfill_sync();
    let expected = control.snapshot().month_usd.expect("control month");

    let locked = TempRoot::new("oc-locked");
    let (db, connection) = locked_opencode_db(&locked);
    connection
        .execute_batch("begin exclusive;")
        .expect("exclusive lock");
    let mut source = month_with_opencode(&locked, &db);
    source.run_ledger_backfill_sync();
    connection.execute_batch("commit;").expect("unlock");
    drop(connection);

    let (tx, rx) = mpsc::channel();
    source.attach_backfill_tx(tx);
    source.backfill_retry = None;
    source.start_ledger_backfill(Instant::now());
    let restarted = rx.recv_timeout(Duration::from_secs(5)).is_ok();
    let month = source.snapshot().month_usd;
    assert!(expected > 0.0);
    assert!(
        restarted || month.is_some_and(|usd| within(usd, expected)),
        "a backfill that could not read OpenCode stored the day as complete: month {month:?}, \
             expected {expected}"
    );
}

#[test]
fn the_backfill_reads_opencode_answers() {
    let root = TempRoot::new("oc-read");
    let (db, connection) = locked_opencode_db(&root);
    drop(connection);
    let mut source = month_with_opencode(&root, &db);
    let (tx, rx) = mpsc::channel();
    source.attach_backfill_tx(tx);
    source.start_ledger_backfill(Instant::now());
    receive_thread_backfill(&mut source, &rx);
    let month = source.snapshot().month_usd;
    assert!(
        month.is_some_and(|usd| usd > 0.0),
        "the backfill lost the OpenCode answer: {month:?}"
    );
}

fn backfill_month_with_db(name: &str, db: Option<&str>) -> Option<f64> {
    let root = TempRoot::new(name);
    root.write(
        "p/far.jsonl",
        &dated_session("2026-11-22", "msg_far"),
        Some(epoch("2026-11-22T10:01:00Z")),
    );
    let now = utc("2026-12-02T12:00:00Z");
    let (_, clock) = movable_clock(now);
    let mut source = root.source(clock);
    if let Some(file) = db {
        let path = root.path.join("oc").join(file);
        fs::create_dir_all(path.parent().expect("a parent")).expect("the folder exists");
        source = source.with_agent(Arc::new(OpenCodeSpec::new(path)));
    }
    let mut source = source.with_ledger(LedgerConfig {
        path: None,
        ledger: preseeded_ledger(now, &[day_of("2026-11-22T00:00:00Z")]),
        memory_since: memory_floor(now, &Utc),
    });
    source.cold_scan().expect("the scan succeeds");
    source.run_ledger_backfill_sync();
    source.maintain_ledger();
    source.snapshot().month_usd
}

#[test]
fn a_missing_opencode_db_still_backfills_the_claude_days() {
    let month = backfill_month_with_db("oc-missing", Some("opencode.db"));
    assert!(
        month.is_some_and(|usd| within(usd, 4.0)),
        "OpenCode is not installed (default db path, no file) and the 30 days stayed a dash: {month:?}"
    );
}

#[test]
fn a_run_without_any_opencode_backfills_the_claude_days() {
    let month = backfill_month_with_db("oc-none", None);
    assert!(
        month.is_some_and(|usd| within(usd, 4.0)),
        "without OpenCode the month must hold the Claude days: {month:?}"
    );
}

fn late_opencode_month(name: &str, completed: &str) -> (f64, f64, f64) {
    let root = TempRoot::new(name);
    let db = opencode_db_in(&root);
    let connection = magic_island_agent_opencode::fixtures::create_fixture_db(&db, true);
    let created = "2026-11-30T23:50:00Z";
    magic_island_agent_opencode::fixtures::insert_session(
        &connection,
        "s1",
        ms(created),
        None,
        ms(created),
    );
    magic_island_agent_opencode::fixtures::insert_answer(
        &connection,
        "m1",
        "s1",
        "assistant",
        ms(created),
        ms(created),
        &magic_island_agent_opencode::fixtures::answer_data(
            ms(created),
            None,
            "claude-opus-5-5",
            0,
            0,
        ),
    );
    magic_island_agent_opencode::fixtures::insert_part(
        &connection,
        &magic_island_agent_opencode::fixtures::FixturePart {
            message_id: "m1",
            session_id: "s1",
            ordinal: 0,
            kind: "tool",
            created: ms(created),
            updated: ms(created),
            data: r#"{"type":"tool","state":{"status":"running"}}"#,
        },
    );
    let evening = utc("2026-11-30T23:55:00Z");
    let (seconds, clock) = movable_clock(evening);
    let mut source = root
        .source(clock)
        .with_agent(Arc::new(OpenCodeSpec::new(db.clone())))
        .with_ledger(LedgerConfig {
            path: None,
            ledger: filled_ledger(
                &Utc,
                day_of("2026-10-25T00:00:00Z"),
                day_of("2026-11-30T00:00:00Z"),
                &[],
            ),
            memory_since: memory_floor(evening, &Utc),
        });
    source.cold_scan().expect("the scan succeeds");
    let finish = |at: &str| {
        connection
            .execute(
                "update session_message set time_updated = ?1, data = ?2 where id = 'm1'",
                rusqlite::params![
                    ms(at),
                    magic_island_agent_opencode::fixtures::answer_data(
                        ms(created),
                        Some(ms(at)),
                        "claude-opus-5-5",
                        1_000_000,
                        0,
                    )
                ],
            )
            .expect("the answer completes");
        connection
            .execute(
                "update session_v2 set time_updated = ?1 where id = 's1'",
                rusqlite::params![ms(at)],
            )
            .expect("the session updates");
    };
    let capture = "2026-12-01T00:31:00Z";
    let early = completed < capture;
    if early {
        seconds.store(utc(completed).timestamp(), Ordering::SeqCst);
        finish(completed);
        source.read_all_agents();
    }
    seconds.store(utc(capture).timestamp(), Ordering::SeqCst);
    source.maintain_ledger();
    if !early {
        seconds.store(utc(completed).timestamp(), Ordering::SeqCst);
        finish(completed);
        source.read_all_agents();
    }
    let now = utc("2026-12-01T01:00:00Z");
    seconds.store(now.timestamp(), Ordering::SeqCst);
    source.maintain_ledger();
    let snapshot = source.snapshot();
    let truth = month_truth(&root.path, Some(&db), &Utc, now);
    (
        snapshot.month_usd.expect("the month is known"),
        snapshot.week_usd,
        truth,
    )
}

#[test]
fn an_opencode_answer_completed_after_the_grace_still_reaches_the_month() {
    let (month, week, truth) = late_opencode_month("late-oc", "2026-12-01T00:45:00Z");
    assert!(
        month + 1e-9 >= week && within(month, truth),
        "Monday was captured before its answer completed: 30 days {month} < week {week}, truth {truth}"
    );
}

#[test]
fn an_opencode_answer_completed_inside_the_grace_is_captured_whole() {
    let (month, week, truth) = late_opencode_month("late-oc-control", "2026-12-01T00:20:00Z");
    assert!(month + 1e-9 >= week && within(month, truth));
}

fn opencode_only(name: &str, ledger: Ledger, days: i64) -> (Option<f64>, f64, usize) {
    let root = TempRoot::missing(name);
    let folder = TempRoot::new(&format!("{name}-oc"));
    let db = folder.path.join("opencode.db");
    let connection = magic_island_agent_opencode::fixtures::create_fixture_db(&db, true);
    magic_island_agent_opencode::fixtures::insert_session(
        &connection,
        "s1",
        ms("2026-11-30T10:00:00Z"),
        Some(ms("2026-11-30T10:01:00Z")),
        ms("2026-11-30T10:01:00Z"),
    );
    completed_opus_answer(
        &connection,
        "m1",
        "s1",
        "2026-11-30T10:00:00Z",
        "2026-11-30T10:01:00Z",
    );
    drop(connection);
    let start = utc("2026-12-02T12:00:00Z");
    let (seconds, clock) = movable_clock(start);
    let mut source = root
        .source(clock)
        .with_agent(Arc::new(OpenCodeSpec::new(db)))
        .with_ledger(LedgerConfig {
            path: None,
            ledger,
            memory_since: memory_floor(start, &Utc),
        });
    let report = source
        .cold_scan()
        .expect("a logs folder that was never there means no Claude");
    assert_eq!(
        report.files, 0,
        "no Claude logs folder means no Claude files"
    );
    source.run_ledger_backfill_sync();
    source.maintain_ledger();
    let mut now = start;
    for step in 0..days * 4 {
        now += TimeDelta::hours(6);
        seconds.store(now.timestamp(), Ordering::SeqCst);
        if step % 4 == 0 {
            source.run_ledger_backfill_sync();
        }
        source.maintain_ledger();
    }
    let snapshot = source.snapshot();
    let today = now.date_naive();
    let missing = source.ledger.as_ref().map_or(0, |ledger| {
        ledger
            .missing(today - TimeDelta::days(29), today, &Utc)
            .len()
    });
    (snapshot.month_usd, snapshot.week_usd, missing)
}

#[test]
fn an_opencode_only_user_sees_this_week_in_the_month() {
    let ledger = filled_ledger(
        &Utc,
        day_of("2026-10-25T00:00:00Z"),
        day_of("2026-11-30T00:00:00Z"),
        &[],
    );
    let (month, week, missing) = opencode_only("oc-only", ledger, 0);
    assert!(
        month.is_some_and(|usd| within(usd, week)),
        "a user without a Claude logs folder: 30 days {month:?}, week {week}, {missing} days missing"
    );
}

#[test]
fn an_opencode_only_user_gets_a_month_within_thirty_five_days() {
    let empty = Ledger::new(PriceTable::embedded().tiers(), Vec::new());
    let (month, _, missing) = opencode_only("oc-only-long", empty, 35);
    assert!(
        month.is_some(),
        "35 days of running without a Claude logs folder and the month is still a dash ({missing} days missing)"
    );
}
