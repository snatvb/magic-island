use super::*;

#[test]
fn a_forty_thousand_answer_session_stores_only_this_week_answers_and_reads_cold_in_two_seconds() {
    let dir = TempDir::new("plan-40k");
    let db = dir.db("opencode");
    let connection = create_fixture_db(&db, false);
    connection.execute_batch("begin").expect("the batch starts");
    insert_session_with_totals(
        &connection,
        "long",
        ms("2026-08-01T00:00:00Z"),
        None,
        ms("2026-11-25T10:05:00Z"),
        &crate::fixtures::FixtureTotals {
            cost: 80.0,
            input: 48_000_000,
            output: 12_000_000,
            reasoning: 0,
            cache_read: 360_000_000,
            cache_write: 0,
            model: Some(r#"{"id":"qwen3.8-flash-next","providerID":"gateway"}"#),
        },
    );
    let start = ms("2026-08-01T00:00:00Z");
    let end = ms("2026-11-22T23:59:00Z");
    let step = (end - start) / 40_000;
    let text = "q".repeat(2_048);
    for a in 0..40_000 {
        let at = start + a * step;
        let data = format!(
            r#"{{"time":{{"created":{at},"completed":{at}}},"model":{{"id":"qwen3.8-flash-next","providerID":"gateway"}},"cost":0.002,"tokens":{{"input":1200,"output":300,"cache":{{"read":9000,"write":0}}}},"content":[{{"type":"text","text":"{text}"}}]}}"#
        );
        insert_answer(
            &connection,
            &format!("msg_{a:026}"),
            "long",
            "assistant",
            at,
            at,
            &data,
        );
    }
    let week_at = ms("2026-11-25T09:00:00Z");
    insert_answer(
        &connection,
        "msg_week",
        "long",
        "assistant",
        week_at,
        week_at,
        &answer_data(week_at, Some(week_at), "qwen3.8-flash-next", 1_000, 0),
    );
    connection.execute_batch("commit;").expect("commits");
    drop(connection);

    let mut reader = OpenCodeReader::new(db.clone(), since());
    let started = Instant::now();
    let rows = reader
        .read_since(since())
        .expect("the cold week read succeeds");
    let elapsed = started.elapsed();
    eprintln!("k5e 40 000-answer fixture cold read: {elapsed:?}");
    assert!(
        elapsed < Duration::from_secs(2),
        "a cold read of the 40 000-answer fixture must not crawl: {elapsed:?}"
    );
    assert_eq!(
        message_ids(&rows.answers),
        vec!["msg_week"],
        "the 40 000 pre-week answers must not be read or stored individually"
    );
    assert_eq!(rows.sessions.len(), 1);
    let stored = rows.sessions[0]
        .totals
        .as_ref()
        .expect("the session row carries OpenCode's own totals");
    assert_eq!(stored.reported_cost, 80.0, "{stored:?}");
    assert_eq!(
        stored.model.as_deref(),
        Some("gateway/qwen3.8-flash-next"),
        "{stored:?}"
    );
}
