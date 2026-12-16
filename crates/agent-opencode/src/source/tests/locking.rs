use super::*;

const LOCK_WAIT: Duration = Duration::from_millis(10);

#[test]
fn a_write_transaction_neither_blocks_nor_hangs_the_week_read() {
    let dir = TempDir::new("busy");
    let db = dir.db("opencode");
    let connection = create_fixture_db(&db, true);
    drop(connection);

    let writer = Connection::open(&db).expect("the writer opens");
    writer
        .execute_batch(
            "begin immediate;
                 insert into session_v2 (id, time_updated) values ('s9', 1);",
        )
        .expect("the write transaction holds");
    let mut reader = OpenCodeReader::new(db.clone(), since());

    let started = Instant::now();
    let outcome = reader.read_since(since());
    let elapsed = started.elapsed();

    assert!(
        elapsed < Duration::from_secs(2),
        "the read took {elapsed:?}"
    );
    let _ = outcome;
    writer.execute_batch("commit;").expect("the writer commits");
}

#[test]
fn read_new_reads_the_week_after_a_week_read_that_failed_on_a_locked_database() {
    let dir = TempDir::new("locked-week");
    let db = dir.db("opencode");
    let writer = create_fixture_db(&db, true);
    writer
        .execute_batch("pragma journal_mode = delete; begin exclusive;")
        .expect("the write lock holds");
    insert_session(
        &writer,
        "s1",
        ms("2026-11-25T10:00:00Z"),
        None,
        ms("2026-11-25T10:05:00Z"),
    );
    insert_answer(
        &writer,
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

    let mut reader = OpenCodeReader::new(db.clone(), since()).with_busy_timeout(LOCK_WAIT);
    assert!(
        reader.read_since(since()).is_err(),
        "a week read during a held write lock must fail"
    );
    writer.execute_batch("commit;").expect("the writer commits");

    let rows = reader
        .read_new()
        .expect("the week still reads after the failed read");
    assert_eq!(rows.sessions.len(), 1);
    assert_eq!(rows.answers.len(), 1);
}

#[test]
fn the_database_can_be_deleted_after_a_read() {
    let dir = TempDir::new("delete");
    let db = dir.db("opencode");
    let writer = create_fixture_db(&db, true);
    insert_session(&writer, "s1", base(), None, base());
    drop(writer);

    let mut reader = OpenCodeReader::new(db.clone(), since());
    reader.read_since(since()).expect("the week reads");
    reader.read_new().expect("the new rows read");

    fs::remove_file(&db).expect(
            "OpenCode cannot delete or replace opencode.db while the island runs: the reader holds the file",
        );
}
