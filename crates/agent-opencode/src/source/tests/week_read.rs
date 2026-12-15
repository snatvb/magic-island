use super::*;

fn totals(model: Option<&str>, cost: f64) -> SessionTotals {
    SessionTotals {
        model: model.map(str::to_string),
        reported_cost: cost,
    }
}

#[test]
fn read_since_reads_sessions_with_their_totals_and_only_this_week_answers() {
    let dir = TempDir::new("read-week");
    let db = dir.db("opencode");
    let connection = create_fixture_db(&db, true);
    insert_session_with_totals(
        &connection,
        "s1",
        ms("2026-11-25T10:00:00Z"),
        None,
        ms("2026-11-25T10:05:00Z"),
        &crate::fixtures::FixtureTotals {
            cost: 8.0,
            input: 1_000_000,
            output: 20,
            reasoning: 5,
            cache_read: 7,
            cache_write: 3,
            model: Some(r#"{"id":"qwen3.8-flash-next","providerID":"gateway","variant":"max"}"#),
        },
    );
    insert_session(
        &connection,
        "s0",
        ms("2026-11-20T10:00:00Z"),
        None,
        ms("2026-11-20T10:05:00Z"),
    );
    insert_session(
        &connection,
        "s2",
        ms("2026-11-25T11:00:00Z"),
        None,
        ms("2026-11-25T11:05:00Z"),
    );
    insert_session_with_totals(
        &connection,
        "s3",
        ms("2026-11-25T12:00:00Z"),
        None,
        ms("2026-11-25T12:05:00Z"),
        &crate::fixtures::FixtureTotals {
            cost: -2.0,
            input: 10,
            output: 0,
            reasoning: 0,
            cache_read: 0,
            cache_write: 0,
            model: None,
        },
    );
    insert_answer(
        &connection,
        "m0",
        "s1",
        "assistant",
        ms("2026-11-20T10:00:00Z"),
        ms("2026-11-20T10:01:00Z"),
        &answer_data(
            ms("2026-11-20T10:00:00Z"),
            Some(ms("2026-11-20T10:01:00Z")),
            "claude-opus-5-5",
            1,
            0,
        ),
    );
    insert_answer(
        &connection,
        "m1",
        "s1",
        "assistant",
        ms("2026-11-25T10:00:00Z"),
        ms("2026-11-25T10:01:00Z"),
        &answer_data(
            ms("2026-11-25T10:00:00Z"),
            Some(ms("2026-11-25T10:01:00Z")),
            "claude-opus-5-5",
            1_000_000,
            0,
        ),
    );
    insert_answer(
        &connection,
        "m2",
        "s1",
        "user",
        ms("2026-11-25T10:02:00Z"),
        ms("2026-11-25T10:02:00Z"),
        &answer_data(ms("2026-11-25T10:02:00Z"), None, "claude-opus-5-5", 1, 0),
    );
    insert_answer(
        &connection,
        "m3",
        "s1",
        "assistant",
        ms("2026-11-25T10:03:00Z"),
        ms("2026-11-25T10:03:00Z"),
        "{ broken json",
    );
    drop(connection);

    let mut reader = OpenCodeReader::new(db.clone(), since());
    let rows = reader.read_since(since()).expect("the week reads");

    assert_eq!(
        rows.sessions,
        vec![
            OpenCodeSessionRow {
                busy: Some(utc("2026-11-25T10:00:00Z")),
                ..session_with_totals(
                    "s1",
                    SessionTotals {
                        model: Some("gateway/qwen3.8-flash-next".to_string()),
                        reported_cost: 8.0,
                    }
                )
            },
            session_row(
                "s2",
                "J:\\proj\\demo",
                "Fix the build",
                Some("2026-11-25T11:00:00Z"),
                None,
            ),
            OpenCodeSessionRow {
                busy: Some(utc("2026-11-25T12:00:00Z")),
                ..session_with_totals("s3", totals(None, 0.0))
            },
        ],
        "rows carry OpenCode's own totals; a negative cost clamps to zero and NULL totals read as none"
    );
    assert_eq!(
        rows.answers,
        vec![answer(
            "s1",
            "m1",
            "2026-11-25T10:00:00Z",
            Some("2026-11-25T10:01:00Z"),
            "claude/claude-opus-5-5",
            1_000_000,
        )],
        "only answers created this week are read individually; a pre-week answer must never be read"
    );
}

#[test]
fn an_odd_session_row_never_blanks_the_other_sessions() {
    let dir = TempDir::new("odd-rows");
    let db = dir.db("opencode");
    let writer = create_fixture_db(&db, true);
    for (id, cost, model) in [
        ("good", "4.5", r#"'{"id":"m","providerID":"p"}'"#),
        ("text-cost", "'x'", "null"),
        ("number-model", "1.25", "42"),
        ("integer-cost", "4", "null"),
        ("infinite-cost", "9e999", "null"),
    ] {
        writer
            .execute(
                &format!(
                    "insert into session_v2 (id, parent_id, directory, title, time_busy, \
                     time_idle, time_updated, cost, model) \
                     values ('{id}', null, 'd', 't', null, null, ?1, {cost}, {model})"
                ),
                params![base()],
            )
            .expect("the odd row inserts");
    }
    drop(writer);

    let mut reader = OpenCodeReader::new(db.clone(), since());
    let rows = reader
        .read_since(since())
        .expect("odd rows never fail the read");
    let read: Vec<(String, Option<SessionTotals>)> = rows
        .sessions
        .into_iter()
        .map(|row| (row.id, row.totals))
        .collect();
    assert_eq!(
        read,
        vec![
            ("good".to_string(), Some(totals(Some("p/m"), 4.5))),
            ("text-cost".to_string(), None),
            ("number-model".to_string(), Some(totals(None, 1.25))),
            ("integer-cost".to_string(), Some(totals(None, 4.0))),
            ("infinite-cost".to_string(), Some(totals(None, 0.0))),
        ]
    );
}

#[test]
fn the_reader_needs_no_account_table() {
    let dir = TempDir::new("no-account");
    let db = dir.db("opencode");
    let connection = create_fixture_db(&db, false);
    insert_session(
        &connection,
        "s1",
        ms("2026-11-25T10:00:00Z"),
        None,
        ms("2026-11-25T10:05:00Z"),
    );
    drop(connection);

    let mut reader = OpenCodeReader::new(db.clone(), since());
    let rows = reader.read_since(since()).expect("the week reads");
    assert_eq!(rows.sessions.len(), 1);
}

#[test]
fn a_week_without_activity_reads_no_answers() {
    let dir = TempDir::new("history");
    let db = dir.db("opencode");
    let writer = create_fixture_db(&db, true);
    writer.execute_batch("begin").expect("the batch starts");
    for session in 0..20 {
        let at = ms("2026-06-01T00:00:00Z") + session * 3_600_000;
        insert_session(
            &writer,
            &format!("old{session}"),
            at,
            Some(at + 60_000),
            at + 60_000,
        );
    }
    writer.execute_batch("commit;").expect("the batch commits");
    drop(writer);

    let mut reader = OpenCodeReader::new(db.clone(), since());
    let week = reader.read_since(since()).expect("the week reads");
    assert_eq!(week, OpenCodeRows::default());

    let new = reader.read_new().expect("nothing happened this week");
    assert_eq!(
        new,
        OpenCodeRows::default(),
        "a week without OpenCode activity must not load the session history"
    );
}
