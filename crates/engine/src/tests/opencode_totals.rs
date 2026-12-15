use super::*;
use magic_island_agent_opencode::OpenCodeSpec;
use magic_island_domain::period::Period;
use magic_island_settings::PERIOD;
use std::sync::Arc;

fn months_long_fixture(path: &Path, answers: i64, content: usize) {
    let connection = magic_island_agent_opencode::fixtures::create_fixture_db(path, false);
    connection.execute_batch("begin").expect("the batch starts");
    let start = ms("2026-08-01T00:00:00Z");
    let end = ms("2026-11-25T10:00:00Z");
    let step = (end - start) / answers;
    let text = "q".repeat(content);
    magic_island_agent_opencode::fixtures::insert_session_with_totals(
        &connection,
        "long",
        start,
        Some(end + 1),
        end + 1,
        &magic_island_agent_opencode::fixtures::FixtureTotals {
            cost: 0.002 * answers as f64,
            input: 1200 * answers,
            output: 300 * answers,
            reasoning: 0,
            cache_read: 9000 * answers,
            cache_write: 0,
            model: Some(r#"{"id":"qwen3.8-flash-next","providerID":"gateway"}"#),
        },
    );
    for a in 0..answers {
        let at = start + a * step;
        let data = format!(
            r#"{{"time":{{"created":{at},"completed":{at}}},"model":{{"id":"qwen3.8-flash-next","providerID":"gateway"}},"cost":0.002,"tokens":{{"input":1200,"output":300,"cache":{{"read":9000,"write":0}}}},"content":[{{"type":"text","text":"{text}"}}]}}"#
        );
        magic_island_agent_opencode::fixtures::insert_answer(
            &connection,
            &format!("msg_{a:026}"),
            "long",
            "assistant",
            at,
            at,
            &data,
        );
        magic_island_agent_opencode::fixtures::insert_answer(
            &connection,
            &format!("usr_{a:026}"),
            "long",
            "user",
            at,
            at,
            "{}",
        );
    }
    connection.execute_batch("commit;").expect("commits");
}

fn k5d_cross_week(name: &str, session_updated: &str) -> (f64, f64) {
    let root = TempRoot::new(name);
    let db = opencode_db_in(&root);
    let connection = magic_island_agent_opencode::fixtures::create_fixture_db(&db, false);
    let started = ms("2026-11-29T23:59:00Z");
    magic_island_agent_opencode::fixtures::insert_session_with_totals(
        &connection,
        "cross",
        started,
        None,
        ms(session_updated),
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
    let million = r#"{"input":1000000,"output":0}"#;
    magic_island_agent_opencode::fixtures::insert_answer(
        &connection,
        "a1",
        "cross",
        "assistant",
        started,
        started,
        &k5d_answer(started, None, k5d_opus(), r#"{"input":0,"output":0}"#, "0"),
    );

    let (seconds, clock) = movable_clock(utc("2026-11-30T00:00:30Z"));
    let mut running = root
        .source(clock)
        .with_agent(Arc::new(OpenCodeSpec::new(db.clone())));
    running.cold_scan().expect("the Monday start reads");

    let done = ms("2026-11-30T00:02:00Z");
    connection
        .execute(
            "update session_message set time_updated = ?1, data = ?2 where id = 'a1'",
            rusqlite::params![
                done,
                k5d_answer(started, Some(done), k5d_opus(), million, "0")
            ],
        )
        .expect("the answer completes");
    connection
        .execute(
            "update session_v2 set time_idle = ?1, time_updated = ?1, cost = 4.0 \
             where id = 'cross'",
            rusqlite::params![done],
        )
        .expect("the session closes");
    seconds.store(utc("2026-11-30T00:03:00Z").timestamp(), Ordering::SeqCst);
    running.forget_old();
    running.read_all_agents();

    let (_, clock) = movable_clock(utc("2026-11-30T00:03:00Z"));
    let mut restarted = root
        .source(clock)
        .with_agent(Arc::new(OpenCodeSpec::new(db)));
    restarted.cold_scan().expect("the restart reads");

    (k5d_row_cost(&running), k5d_row_cost(&restarted))
}

fn claude_prompt_line(at: &str) -> String {
    format!(r#"{{"type":"user","timestamp":"{at}","message":{{"role":"user","content":"Go"}}}}"#)
}

fn claude_assistant_line(at: &str, id: &str, model: &str) -> String {
    format!(
        r#"{{"type":"assistant","timestamp":"{at}","requestId":"req_{id}","message":{{"id":"{id}","model":"{model}","stop_reason":"end_turn","usage":{{"input_tokens":1000,"output_tokens":10}}}}}}"#
    )
}

#[test]
fn an_answer_started_on_sunday_and_finished_on_monday_is_counted() {
    let (running_row, restarted_row) = k5d_cross_week("k5d-cross-week", "2026-11-29T23:59:00Z");
    eprintln!(
        "k5d cross-week answer, session row last touched on Sunday: running ${running_row:.2}, after a restart ${restarted_row:.2}"
    );
    assert!(
        (running_row - restarted_row).abs() < 1e-6,
        "an answer begun at 23:59 on Sunday and finished on Monday: the running island shows ${running_row:.2}, a restart ${restarted_row:.2}"
    );
    assert!(
        within(running_row, 4.0),
        "the whole session must be counted once from the totals: ${running_row:.2}"
    );
}

#[test]
fn an_answer_streaming_over_midnight_in_a_session_touched_after_it_is_counted() {
    let (running_row, restarted_row) =
        k5d_cross_week("k5d-cross-week-touched", "2026-11-30T00:00:10Z");
    eprintln!(
        "k5d cross-week answer, session row touched at 00:00:10 Monday: running ${running_row:.2}, after a restart ${restarted_row:.2}"
    );
    assert!(
        (running_row - restarted_row).abs() < 1e-6,
        "an answer streaming over midnight: the running island shows ${running_row:.2}, a restart ${restarted_row:.2}"
    );
    assert!(
        within(running_row, 4.0),
        "the streaming answer must be counted once through the totals: ${running_row:.2}"
    );
}

#[test]
fn an_own_price_never_moves_a_row_whose_answers_are_outside_the_period() {
    let root = TempRoot::new("k5e-reprice");
    let db = opencode_db_in(&root);
    let connection = magic_island_agent_opencode::fixtures::create_fixture_db(&db, false);
    let old = ms("2026-11-10T10:00:00Z");
    magic_island_agent_opencode::fixtures::insert_session_with_totals(
        &connection,
        "old",
        ms("2026-11-25T10:04:00Z"),
        Some(ms("2026-11-25T10:05:00Z")),
        ms("2026-11-25T10:05:00Z"),
        &magic_island_agent_opencode::fixtures::FixtureTotals {
            cost: 4.0,
            input: 1_000_000,
            output: 0,
            reasoning: 0,
            cache_read: 0,
            cache_write: 0,
            model: Some(r#"{"id":"qwen3.8-flash-next"}"#),
        },
    );
    magic_island_agent_opencode::fixtures::insert_answer(
        &connection,
        "oct",
        "old",
        "assistant",
        old,
        old,
        &k5d_answer(
            old,
            Some(old),
            r#"{"id":"qwen3.8-flash-next"}"#,
            r#"{"input":1000000,"output":0}"#,
            "0",
        ),
    );
    drop(connection);
    let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
    let mut source = root
        .source(clock)
        .with_agent(Arc::new(OpenCodeSpec::new(db)));
    source.cold_scan().expect("the scan reads");
    assert!(
        within(k5d_row_cost(&source), 0.0),
        "the row holds the seven-day money only; the answer from before the window is not in it"
    );

    source.set_price_settings(qwen_price(1.0).into());

    assert!(
        within(k5d_row_cost(&source), 0.0),
        "the answer from before the window stays out of the row at any price: {:?}",
        k5d_row_cost(&source)
    );
}

#[test]
fn models_used_before_the_week_are_not_labelled_priced_by_the_agent() {
    let root = TempRoot::new("k5d-labels");
    let log = [
        claude_prompt_line("2026-11-27T10:00:00.000Z"),
        claude_assistant_line("2026-11-27T10:00:05.000Z", "msg_old", "gpt-mystery-1"),
        claude_prompt_line("2026-11-30T10:00:00.000Z"),
        claude_assistant_line("2026-11-30T10:00:05.000Z", "msg_new", "claude-opus-5-5"),
    ]
    .join("\n");
    root.write("p/long.jsonl", &log, None);
    let db = opencode_db_in(&root);
    let connection = magic_island_agent_opencode::fixtures::create_fixture_db(&db, false);
    let old = ms("2026-11-27T10:00:00Z");
    let now = ms("2026-11-30T10:00:00Z");
    magic_island_agent_opencode::fixtures::insert_session(
        &connection,
        "oc",
        now,
        Some(now + 1_000),
        now + 1_000,
    );
    magic_island_agent_opencode::fixtures::insert_answer(
        &connection,
        "old",
        "oc",
        "assistant",
        old,
        old,
        &k5d_answer(
            old,
            Some(old),
            r#"{"id":"old-model","providerID":"gateway"}"#,
            r#"{"input":1000,"output":10}"#,
            "0",
        ),
    );
    magic_island_agent_opencode::fixtures::insert_answer(
        &connection,
        "new",
        "oc",
        "assistant",
        now,
        now,
        &k5d_answer(
            now,
            Some(now),
            r#"{"id":"new-model","providerID":"gateway"}"#,
            r#"{"input":1000,"output":10}"#,
            "0.5",
        ),
    );
    drop(connection);

    let (_, clock) = movable_clock(utc("2026-11-30T12:00:00Z"));
    let mut source = root
        .source(clock)
        .with_agent(Arc::new(OpenCodeSpec::new(db)));
    source.cold_scan().expect("both sources read");
    let snapshot = source.snapshot();
    let reported = &snapshot.reported_models;
    assert!(
        !reported.contains("gpt-mystery-1"),
        "Claude Code never prices an answer, yet a model it used last Friday counts as priced by the agent"
    );
    assert!(
        !reported.contains("gateway/old-model"),
        "OpenCode reported no cost for gateway/old-model, yet it counts as priced by the agent"
    );
    assert!(
        reported.contains("gateway/new-model"),
        "OpenCode priced gateway/new-model at $0.50 this week, so it must count as priced by the agent"
    );
}

#[test]
fn a_model_priced_only_in_the_session_totals_is_labelled_priced_by_the_agent() {
    let root = TempRoot::new("k5e-labels");
    let db = opencode_db_in(&root);
    let connection = magic_island_agent_opencode::fixtures::create_fixture_db(&db, false);
    let now = ms("2026-11-30T10:00:00Z");
    magic_island_agent_opencode::fixtures::insert_session_with_totals(
        &connection,
        "oc",
        now,
        Some(now + 1_000),
        now + 1_000,
        &magic_island_agent_opencode::fixtures::FixtureTotals {
            cost: 5.0,
            input: 1_000_000,
            output: 0,
            reasoning: 0,
            cache_read: 0,
            cache_write: 0,
            model: Some(r#"{"id":"mystery-1","providerID":"gateway"}"#),
        },
    );
    drop(connection);

    let (_, clock) = movable_clock(utc("2026-11-30T12:00:00Z"));
    let mut source = root
        .source(clock)
        .with_agent(Arc::new(OpenCodeSpec::new(db)));
    source.cold_scan().expect("the scan reads");
    let snapshot = source.snapshot();
    assert!(
        snapshot.models_seen.contains("gateway/mystery-1"),
        "the totals model reaches the price list"
    );
    assert!(
        snapshot.reported_models.contains("gateway/mystery-1"),
        "OpenCode reported $5.00 for the session this model ran, so it must count as priced by the agent"
    );
    assert!(
        snapshot.unpriced_models.is_empty(),
        "{:?}",
        snapshot.unpriced_models
    );
}

#[test]
fn a_forty_thousand_answer_session_since_august_stores_only_the_seven_day_answers() {
    let root = TempRoot::new("opencode-months");
    let db = opencode_db_in(&root);
    months_long_fixture(&db, 40_000, 2_048);
    let window_answers = {
        let connection = rusqlite::Connection::open(&db).expect("the fixture opens");
        connection
            .query_row(
                "select count(*) from session_message \
                 where type = 'assistant' and time_created >= ?1",
                rusqlite::params![ms("2026-11-19T00:00:00Z")],
                |row| row.get::<_, i64>(0),
            )
            .expect("the count reads")
    };
    let mut source = opencode_source(&root, &db, "2026-11-25T10:05:00Z");
    source
        .speed_switches()
        .choices()
        .set(&PERIOD, Period::Days7);

    let started = Instant::now();
    source.cold_scan().expect("the scan succeeds");
    let cold = started.elapsed();

    let session = source.sessions().next().expect("the session is there");
    let stored = session.message_count();
    let snapshot = source.snapshot();
    let row = snapshot
        .rows
        .iter()
        .find(|row| row.provider == Provider::OpenCode)
        .expect("the opencode session shows up");
    eprintln!(
        "k5e: one session of 40 000 answers since August: cold read {cold:?}, stored {stored}, row ${:.2}, week ${:.2}",
        row.cost_usd, snapshot.week_usd
    );
    assert!(
        cold < std::time::Duration::from_secs(2),
        "a cold read of the 40 000-answer fixture must not crawl: {cold:?}"
    );
    assert!(
        stored as i64 == window_answers,
        "only the seven-day {window_answers} answers may be stored individually, the session keeps {stored}"
    );
    let window_cost = window_answers as f64 * 0.002;
    assert!(
        (row.cost_usd - window_cost).abs() < 0.01,
        "the row must cost the seven-day answers ${window_cost:.2}: {:?}",
        row.cost_usd
    );
    assert!(
        snapshot
            .reported_models
            .iter()
            .any(|model| model == "gateway/qwen3.8-flash-next"),
        "the totals-priced model must read as priced by the agent: {:?}",
        snapshot.reported_models
    );
}

#[test]
fn twenty_new_reads_of_a_loaded_opencode_database_are_measured() {
    let root = TempRoot::new("opencode-poll-cost");
    let db = opencode_db_in(&root);
    let connection = magic_island_agent_opencode::fixtures::create_fixture_db(&db, false);
    let at = ms("2026-11-25T10:00:00Z");
    connection.execute_batch("begin").expect("the batch starts");
    for session in 0..50 {
        let id = format!("s{session}");
        magic_island_agent_opencode::fixtures::insert_session(&connection, &id, at, Some(at), at);
        for answer in 0..100 {
            magic_island_agent_opencode::fixtures::insert_answer(
                &connection,
                &format!("m{session}_{answer:03}"),
                &id,
                "assistant",
                at,
                at,
                &magic_island_agent_opencode::fixtures::answer_data(
                    at,
                    None,
                    "claude-opus-5-5",
                    1,
                    0,
                ),
            );
        }
    }
    connection
        .execute_batch("commit;")
        .expect("the batch commits");
    drop(connection);
    let mut source = opencode_source(&root, &db, "2026-11-25T10:05:00Z");
    source.cold_scan().expect("the scan succeeds");

    let mut runs: Vec<Duration> = Vec::new();
    for _ in 0..20 {
        let started = Instant::now();
        source.read_all_agents();
        runs.push(started.elapsed());
    }
    runs.sort();
    eprintln!(
        "opencode poll cost: 20 new reads of 50 sessions and 5 000 answers, median {:?}, max {:?}",
        runs[10], runs[19]
    );

    assert_eq!(source.sessions().count(), 50);
    assert!(
        runs[19] < Duration::from_secs(2),
        "a poll read must not crawl: {:?}",
        runs[19]
    );
}
