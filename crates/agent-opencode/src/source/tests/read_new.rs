use super::*;

#[test]
fn read_new_reads_the_week_when_the_week_was_never_read() {
    let dir = TempDir::new("new-before-week");
    let db = dir.db("opencode");
    let connection = create_fixture_db(&db, true);
    insert_session(
        &connection,
        "s1",
        ms("2026-11-25T10:00:00Z"),
        None,
        ms("2026-11-25T10:05:00Z"),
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
            1,
            0,
        ),
    );
    drop(connection);

    let mut reader = OpenCodeReader::new(db.clone(), since());
    let rows = reader
        .read_new()
        .expect("the first read_new reads the week itself");

    assert_eq!(
        rows.sessions,
        vec![session_row(
            "s1",
            "J:\\proj\\demo",
            "Fix the build",
            Some("2026-11-25T10:00:00Z"),
            None,
        )]
    );
    assert_eq!(
        rows.answers,
        vec![answer(
            "s1",
            "m1",
            "2026-11-25T10:00:00Z",
            Some("2026-11-25T10:01:00Z"),
            "claude/claude-opus-5-5",
            1,
        )]
    );
}

#[test]
fn read_new_returns_the_new_answer_and_repeats_the_rows_at_the_mark() {
    let dir = TempDir::new("new-insert");
    let db = dir.db("opencode");
    let connection = create_fixture_db(&db, true);
    insert_session(
        &connection,
        "s1",
        ms("2026-11-25T10:00:00Z"),
        None,
        ms("2026-11-25T10:05:00Z"),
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
            1,
            0,
        ),
    );

    let mut reader = OpenCodeReader::new(db.clone(), since());
    reader.read_since(since()).expect("the week reads");

    insert_answer(
        &connection,
        "m2",
        "s1",
        "assistant",
        ms("2026-11-25T10:10:00Z"),
        ms("2026-11-25T10:11:00Z"),
        &answer_data(
            ms("2026-11-25T10:10:00Z"),
            Some(ms("2026-11-25T10:11:00Z")),
            "claude-opus-5-5",
            1,
            0,
        ),
    );
    let rows = reader.read_new().expect("the new answer reads");

    assert_eq!(
        rows.sessions,
        vec![session_row(
            "s1",
            "J:\\proj\\demo",
            "Fix the build",
            Some("2026-11-25T10:00:00Z"),
            None,
        )]
    );
    assert_eq!(
        rows.answers,
        vec![
            answer(
                "s1",
                "m1",
                "2026-11-25T10:00:00Z",
                Some("2026-11-25T10:01:00Z"),
                "claude/claude-opus-5-5",
                1,
            ),
            answer(
                "s1",
                "m2",
                "2026-11-25T10:10:00Z",
                Some("2026-11-25T10:11:00Z"),
                "claude/claude-opus-5-5",
                1,
            ),
        ],
        "the row at the mark is read once more, which is harmless: sessions and answers are keyed by id"
    );
}

#[test]
fn read_new_returns_a_streaming_answer_again_once_it_is_completed() {
    let dir = TempDir::new("new-streaming");
    let db = dir.db("opencode");
    let connection = create_fixture_db(&db, true);
    insert_session(
        &connection,
        "s1",
        ms("2026-11-25T10:00:00Z"),
        None,
        ms("2026-11-25T10:05:00Z"),
    );
    insert_answer(
        &connection,
        "m1",
        "s1",
        "assistant",
        ms("2026-11-25T10:00:00Z"),
        ms("2026-11-25T10:00:30Z"),
        &answer_data(ms("2026-11-25T10:00:00Z"), None, "claude-opus-5-5", 5, 0),
    );

    let mut reader = OpenCodeReader::new(db.clone(), since());
    reader.read_since(since()).expect("the week reads");

    connection
        .execute(
            "update session_message set data = ?1, time_updated = ?2 where id = 'm1'",
            params![
                answer_data(
                    ms("2026-11-25T10:00:00Z"),
                    Some(ms("2026-11-25T10:01:00Z")),
                    "claude-opus-5-5",
                    5,
                    0
                ),
                ms("2026-11-25T10:01:00Z"),
            ],
        )
        .expect("the answer updates");
    let rows = reader.read_new().expect("the completed answer reads again");

    assert_eq!(
        rows.answers,
        vec![answer(
            "s1",
            "m1",
            "2026-11-25T10:00:00Z",
            Some("2026-11-25T10:01:00Z"),
            "claude/claude-opus-5-5",
            5,
        )]
    );
}

#[test]
fn read_new_returns_a_session_whose_row_was_updated() {
    let dir = TempDir::new("new-session");
    let db = dir.db("opencode");
    let connection = create_fixture_db(&db, true);
    insert_session(
        &connection,
        "s1",
        ms("2026-11-25T10:00:00Z"),
        None,
        ms("2026-11-25T10:05:00Z"),
    );

    let mut reader = OpenCodeReader::new(db.clone(), since());
    reader.read_since(since()).expect("the week reads");

    connection
        .execute(
            "update session_v2 set title = 'Renamed', time_updated = ?1 where id = 's1'",
            params![ms("2026-11-25T10:06:00Z")],
        )
        .expect("the session updates");
    let rows = reader.read_new().expect("the updated session reads again");

    assert_eq!(
        rows.sessions,
        vec![OpenCodeSessionRow {
            id: "s1".to_string(),
            parent_id: None,
            directory: Some("J:\\proj\\demo".to_string()),
            title: Some("Renamed".to_string()),
            busy: Some(utc("2026-11-25T10:00:00Z")),
            idle: None,
            totals: None,
        }]
    );
}

#[test]
fn read_new_repeats_the_rows_at_the_mark_of_an_unchanged_database() {
    let dir = TempDir::new("new-unchanged");
    let db = dir.db("opencode");
    let connection = create_fixture_db(&db, true);
    insert_session(
        &connection,
        "s1",
        ms("2026-11-25T10:00:00Z"),
        None,
        ms("2026-11-25T10:05:00Z"),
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
            1,
            0,
        ),
    );
    drop(connection);

    let mut reader = OpenCodeReader::new(db.clone(), since());
    reader.read_since(since()).expect("the week reads");

    let first = reader.read_new().expect("nothing changed");
    let second = reader.read_new().expect("nothing changed");
    assert_eq!(first, second);
    assert_eq!(
        first,
        OpenCodeRows {
            sessions: vec![session_row(
                "s1",
                "J:\\proj\\demo",
                "Fix the build",
                Some("2026-11-25T10:00:00Z"),
                None,
            )],
            answers: vec![answer(
                "s1",
                "m1",
                "2026-11-25T10:00:00Z",
                Some("2026-11-25T10:01:00Z"),
                "claude/claude-opus-5-5",
                1,
            )],
        }
    );
}

#[test]
fn read_new_reads_a_database_created_after_the_reader_was_made() {
    let dir = TempDir::new("late-database");
    let db = dir.db("opencode");
    let mut reader = OpenCodeReader::new(db.clone(), since());

    let connection = create_fixture_db(&db, true);
    insert_session(
        &connection,
        "s1",
        ms("2026-11-25T10:00:00Z"),
        None,
        ms("2026-11-25T10:05:00Z"),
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
            1,
            0,
        ),
    );
    drop(connection);

    let rows = reader
        .read_new()
        .expect("a database created after the reader was made still reads");
    assert_eq!(rows.sessions.len(), 1);
    assert_eq!(rows.answers.len(), 1);
}
