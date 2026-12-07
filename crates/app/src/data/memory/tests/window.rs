use crate::data::tests::*;
use crate::data::*;
use magic_island_agent_opencode::OpenCodeSpec;
use magic_island_core::period::Period;
use magic_island_core::session::Provider;
use magic_island_core::settings::PERIOD;
use std::sync::atomic::Ordering;

#[test]
fn forget_old_drops_sessions_past_the_seven_days_and_keeps_the_current_row() {
    let root = TempRoot::new("forget-old");
    let old = format!(
        "{}\n{}",
        prompt("2026-11-18T10:00:00.000Z"),
        opus_line("2026-11-18T10:01:00.000Z", "msg_old", "end_turn")
    );
    let edge = format!(
        "{}\n{}",
        prompt("2026-11-19T00:00:00.000Z"),
        opus_line("2026-11-19T00:01:00.000Z", "msg_edge", "end_turn")
    );
    let current = format!(
        "{}\n{}",
        prompt("2026-11-25T06:00:00.000Z"),
        opus_line("2026-11-25T06:05:00.000Z", "msg_now", "end_turn")
    );
    root.write("p/old.jsonl", &old, None);
    root.write("p/edge.jsonl", &edge, None);
    root.write("p/current.jsonl", &current, None);
    let (_, clock) = movable_clock(utc("2026-11-25T06:20:00Z"));
    let mut source = root.source(clock);
    source.cold_scan().expect("scan succeeds");

    let before = source.snapshot();
    assert!(within(before.today_usd, 4.0), "{:?}", before.today_usd);
    assert_eq!(before.rows.len(), 1);

    assert_eq!(
        source.forget_old(),
        1,
        "only the session before the seven days goes"
    );

    let after = source.snapshot();
    assert_eq!(after.rows, before.rows);
    assert!(within(after.today_usd, before.today_usd));
    assert!(within(after.week_usd, before.week_usd));
}

#[test]
fn the_cost_of_an_opencode_row_does_not_depend_on_when_the_island_started() {
    let root = TempRoot::new("opencode-uptime");
    let db = opencode_db_in(&root);
    let connection = magic_island_agent_opencode::fixtures::create_fixture_db(&db, true);
    magic_island_agent_opencode::fixtures::insert_session_with_totals(
        &connection,
        "long",
        ms("2026-11-29T23:50:00Z"),
        None,
        ms("2026-11-29T23:55:00Z"),
        &magic_island_agent_opencode::fixtures::FixtureTotals {
            cost: 4.0,
            input: 1_000_000,
            output: 0,
            reasoning: 0,
            cache_read: 0,
            cache_write: 0,
            model: Some(r#"{"id":"claude-opus-5-5","providerID":"anthropic"}"#),
        },
    );
    completed_opus_answer(
        &connection,
        "sunday",
        "long",
        "2026-11-29T23:55:00Z",
        "2026-11-29T23:55:00Z",
    );

    let (seconds, clock) = movable_clock(utc("2026-11-29T23:56:00Z"));
    let mut since_sunday = root
        .source(clock)
        .with_agent(Arc::new(OpenCodeSpec::new(db.clone())));
    since_sunday.cold_scan().expect("the scan succeeds");
    seconds.store(utc("2026-11-30T00:01:00Z").timestamp(), Ordering::SeqCst);
    since_sunday.forget_old();
    connection
        .execute(
            "update session_v2 set time_updated = ?1, cost = 8.0 where id = 'long'",
            rusqlite::params![ms("2026-11-30T00:03:00Z")],
        )
        .expect("the session updates on Monday");
    completed_opus_answer(
        &connection,
        "monday",
        "long",
        "2026-11-30T00:03:00Z",
        "2026-11-30T00:03:00Z",
    );
    seconds.store(utc("2026-11-30T00:05:00Z").timestamp(), Ordering::SeqCst);
    since_sunday.read_all_agents();

    let (_, clock) = movable_clock(utc("2026-11-30T00:05:00Z"));
    let mut since_monday = root
        .source(clock)
        .with_agent(Arc::new(OpenCodeSpec::new(db.clone())));
    since_monday.cold_scan().expect("the scan succeeds");

    let row_cost = |source: &DataSource<Utc>| {
        source
            .speed_switches()
            .choices()
            .set(&PERIOD, Period::Days7);
        source
            .snapshot()
            .rows
            .iter()
            .find(|row| row.provider == Provider::OpenCode)
            .expect("the opencode session shows up")
            .cost_usd
    };
    assert!(
        within(row_cost(&since_monday), 8.0),
        "an island started on Monday must show the whole session, Sunday answers included: {:?}",
        row_cost(&since_monday)
    );
    assert!(
        within(row_cost(&since_sunday), row_cost(&since_monday)),
        "one running session costs {:?} for the island that ran over midnight and {:?} for one restarted on Monday",
        row_cost(&since_sunday),
        row_cost(&since_monday)
    );
}

#[test]
fn forget_old_drops_an_idle_opencode_session_and_keeps_a_running_one() {
    let root = TempRoot::new("opencode-forget");
    let db = opencode_db_in(&root);
    let connection = magic_island_agent_opencode::fixtures::create_fixture_db(&db, true);
    magic_island_agent_opencode::fixtures::insert_session(
        &connection,
        "idle_old",
        ms("2026-11-23T05:00:00Z"),
        Some(ms("2026-11-23T05:05:00Z")),
        ms("2026-11-23T05:05:00Z"),
    );
    magic_island_agent_opencode::fixtures::insert_session(
        &connection,
        "idle",
        ms("2026-11-25T05:00:00Z"),
        Some(ms("2026-11-25T05:05:00Z")),
        ms("2026-11-25T05:05:00Z"),
    );
    magic_island_agent_opencode::fixtures::insert_session(
        &connection,
        "live",
        ms("2026-11-30T11:55:00Z"),
        None,
        ms("2026-11-30T11:56:00Z"),
    );
    drop(connection);
    let (seconds, clock) = movable_clock(utc("2026-11-25T06:20:00Z"));
    let mut source = root
        .source(clock)
        .with_agent(Arc::new(OpenCodeSpec::new(db)));
    source.cold_scan().expect("the scan succeeds");
    let before = source.snapshot();
    assert_eq!(before.rows.len(), 2, "{:?}", before.rows);

    seconds.store(utc("2026-11-30T12:00:00Z").timestamp(), Ordering::SeqCst);
    assert_eq!(
        source.forget_old(),
        1,
        "the session idle since Monday 23 November goes; Wednesday 25 stays"
    );

    let after = source.snapshot();
    assert_eq!(after.rows.len(), 1, "{:?}", after.rows);
    assert_eq!(
        after.rows[0].running_since,
        Some(utc("2026-11-30T11:55:00Z")),
        "the running session must survive the sweep"
    );
}

#[test]
fn an_unpriced_session_inside_the_seven_days_shows_what_a_restart_shows() {
    let root = TempRoot::new("rollover-unpriced");
    let db = opencode_db_in(&root);
    let connection = magic_island_agent_opencode::fixtures::create_fixture_db(&db, true);
    magic_island_agent_opencode::fixtures::insert_session_with_totals(
        &connection,
        "s",
        ms("2026-11-19T12:00:00Z"),
        Some(ms("2026-11-19T12:01:00Z")),
        ms("2026-11-19T12:01:00Z"),
        &magic_island_agent_opencode::fixtures::FixtureTotals {
            cost: 0.0,
            input: 0,
            output: 0,
            reasoning: 0,
            cache_read: 0,
            cache_write: 0,
            model: Some(r#"{"id":"claude-opus-5-5","providerID":"anthropic"}"#),
        },
    );
    completed_opus_answer(
        &connection,
        "old",
        "s",
        "2026-11-19T12:00:00Z",
        "2026-11-19T12:01:00Z",
    );
    let (seconds, clock) = movable_clock(utc("2026-11-20T10:05:00Z"));
    let mut running = root
        .source(clock)
        .with_agent(Arc::new(OpenCodeSpec::new(db.clone())));
    running.cold_scan().expect("the scan succeeds");

    completed_opus_answer(
        &connection,
        "new",
        "s",
        "2026-11-25T10:00:00Z",
        "2026-11-25T10:01:00Z",
    );
    connection
            .execute(
                "update session_v2 set time_busy = ?1, time_idle = ?2, time_updated = ?2 where id = 's'",
                rusqlite::params![ms("2026-11-25T10:00:00Z"), ms("2026-11-25T10:01:00Z")],
            )
            .expect("the session resumes");
    seconds.store(utc("2026-11-25T10:05:00Z").timestamp(), Ordering::SeqCst);
    running.forget_old();
    running.read_all_agents();

    let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
    let mut restarted = root
        .source(clock)
        .with_agent(Arc::new(OpenCodeSpec::new(db)));
    restarted.cold_scan().expect("the restart reads");

    assert!(
        within(k5d_row_cost(&restarted), 8.0),
        "{:?}",
        k5d_row_cost(&restarted)
    );
    assert!(
        within(k5d_row_cost(&running), k5d_row_cost(&restarted)),
        "OpenCode did not price the session: the running island shows {:?}, a restart shows {:?}",
        k5d_row_cost(&running),
        k5d_row_cost(&restarted)
    );
}

#[test]
fn a_second_read_after_the_rollover_counts_the_sunday_answer_once() {
    let root = TempRoot::new("k5d-second-read");
    let db = opencode_db_in(&root);
    let connection = magic_island_agent_opencode::fixtures::create_fixture_db(&db, false);
    let sunday = ms("2026-11-29T10:00:00Z");
    magic_island_agent_opencode::fixtures::insert_session_with_totals(
        &connection,
        "long",
        sunday,
        Some(sunday + 1_000),
        sunday + 1_000,
        &magic_island_agent_opencode::fixtures::FixtureTotals {
            cost: 4.0,
            input: 1_000_000,
            output: 0,
            reasoning: 0,
            cache_read: 0,
            cache_write: 0,
            model: Some(r#"{"id":"claude-opus-5-5","providerID":"anthropic"}"#),
        },
    );
    let million = r#"{"input":1000000,"output":0}"#;
    magic_island_agent_opencode::fixtures::insert_answer(
        &connection,
        "sun",
        "long",
        "assistant",
        sunday,
        sunday,
        &k5d_answer(sunday, Some(sunday), k5d_opus(), million, "0"),
    );

    let (seconds, clock) = movable_clock(utc("2026-11-29T12:00:00Z"));
    let mut source = root
        .source(clock)
        .with_agent(Arc::new(OpenCodeSpec::new(db.clone())));
    source.cold_scan().expect("the Sunday scan reads");
    let sunday_row = k5d_row_cost(&source);
    assert!(within(sunday_row, 4.0), "Sunday row: {sunday_row:?}");

    let monday = ms("2026-11-30T08:00:00Z");
    magic_island_agent_opencode::fixtures::insert_answer(
        &connection,
        "mon",
        "long",
        "assistant",
        monday,
        monday,
        &k5d_answer(monday, Some(monday), k5d_opus(), million, "0"),
    );
    connection
        .execute(
            "update session_v2 set time_busy = ?1, time_idle = ?2, time_updated = ?2, \
                 cost = 8.0 where id = 'long'",
            rusqlite::params![monday, monday + 1_000],
        )
        .expect("the session runs on Monday");
    seconds.store(utc("2026-11-30T09:00:00Z").timestamp(), Ordering::SeqCst);
    source.forget_old();
    source.read_all_agents();
    let monday_row = k5d_row_cost(&source);
    assert!(within(monday_row, 8.0), "Monday row: {monday_row:?}");

    source.cold_scan().expect("the logs folder came back");
    let after_second_scan = k5d_row_cost(&source);
    let week = source.snapshot().week_usd;

    let (_, clock) = movable_clock(utc("2026-11-30T09:00:00Z"));
    let mut restarted = root
        .source(clock)
        .with_agent(Arc::new(OpenCodeSpec::new(db.clone())));
    restarted.cold_scan().expect("the restart reads");
    let restarted_row = k5d_row_cost(&restarted);
    eprintln!(
        "k5d second week read: Sunday ${sunday_row:.2}, Monday ${monday_row:.2}, after a second cold scan ${after_second_scan:.2} (week ${week:.2}), restart ${restarted_row:.2}"
    );
    assert!(
        (after_second_scan - restarted_row).abs() < 1e-6,
        "the logs folder came back on Monday and the cold scan ran again: row ${after_second_scan:.2}, the same data after a restart ${restarted_row:.2}"
    );
    assert!(
        within(after_second_scan, 8.0),
        "row after rollover: {after_second_scan:?}"
    );
    assert!(
        within(week, 8.0),
        "the seven days hold the Sunday and Monday answers, each once: {week:?}"
    );
}

#[test]
fn an_old_session_resumed_mid_week_costs_the_same_running_and_restarted() {
    let root = TempRoot::new("k5d-resumed");
    let db = opencode_db_in(&root);
    let connection = magic_island_agent_opencode::fixtures::create_fixture_db(&db, false);
    let october = ms("2026-10-10T10:00:00Z");
    magic_island_agent_opencode::fixtures::insert_session_with_totals(
        &connection,
        "old",
        october,
        Some(october + 1_000),
        october + 1_000,
        &magic_island_agent_opencode::fixtures::FixtureTotals {
            cost: 4.0,
            input: 1_000_000,
            output: 0,
            reasoning: 0,
            cache_read: 0,
            cache_write: 0,
            model: Some(r#"{"id":"claude-opus-5-5","providerID":"anthropic"}"#),
        },
    );
    let million = r#"{"input":1000000,"output":0}"#;
    magic_island_agent_opencode::fixtures::insert_answer(
        &connection,
        "oct",
        "old",
        "assistant",
        october,
        october,
        &k5d_answer(october, Some(october), k5d_opus(), million, "0"),
    );

    let (seconds, clock) = movable_clock(utc("2026-11-25T09:00:00Z"));
    let mut running = root
        .source(clock)
        .with_agent(Arc::new(OpenCodeSpec::new(db.clone())));
    running.cold_scan().expect("the Wednesday start reads");

    let now = ms("2026-11-25T10:00:00Z");
    magic_island_agent_opencode::fixtures::insert_answer(
        &connection,
        "nov",
        "old",
        "assistant",
        now,
        now,
        &k5d_answer(now, Some(now), k5d_opus(), million, "0"),
    );
    connection
        .execute(
            "update session_v2 set time_busy = ?1, time_idle = ?2, time_updated = ?2, \
                 cost = 8.0 where id = 'old'",
            rusqlite::params![now, now + 1_000],
        )
        .expect("the session runs again on Wednesday");
    seconds.store(utc("2026-11-25T10:05:00Z").timestamp(), Ordering::SeqCst);
    running.forget_old();
    running.read_all_agents();

    let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
    let mut restarted = root
        .source(clock)
        .with_agent(Arc::new(OpenCodeSpec::new(db)));
    restarted.cold_scan().expect("the restart reads");

    let running_row = k5d_row_cost(&running);
    let restarted_row = k5d_row_cost(&restarted);
    eprintln!("k5d resumed session: running ${running_row:.2}, restarted ${restarted_row:.2}");
    assert!(
        (running_row - restarted_row).abs() < 1e-6,
        "a session from October continued on Wednesday: running ${running_row:.2}, restarted ${restarted_row:.2}"
    );
    assert!(
        within(restarted_row, 4.0),
        "the island first seeing the session on Wednesday must show the seven-day answers only, the October one is out: {restarted_row:?}"
    );
}
