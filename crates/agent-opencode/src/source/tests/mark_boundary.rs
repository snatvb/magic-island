use super::*;

fn at(millis: i64) -> DateTime<Utc> {
    DateTime::from_timestamp_millis(millis).expect("a timestamp inside the chrono range")
}

#[test]
fn a_session_updated_in_the_same_millisecond_as_the_mark_is_read() {
    let dir = TempDir::new("same-ms-session");
    let db = dir.db("opencode");
    let writer = create_fixture_db(&db, true);
    insert_session(&writer, "a", base(), None, base() + 100);
    let mut reader = OpenCodeReader::new(db.clone(), since());
    reader.read_since(since()).expect("the week reads");

    insert_session(&writer, "b", base(), None, base() + 200);
    reader.read_new().expect("the new session reads");
    writer
        .execute(
            "update session_v2 set time_idle = ?2, time_updated = ?2 where id = ?1",
            params!["a", base() + 200],
        )
        .expect("session a closes");

    let rows = reader.read_new().expect("the closed session reads");
    let closed = rows
        .sessions
        .iter()
        .find(|row| row.id == "a")
        .expect("a session updated in the same millisecond as the mark is read");
    assert_eq!(closed.idle, Some(at(base() + 200)));
}

#[test]
fn a_completion_written_in_the_same_millisecond_as_the_newest_update_is_read() {
    let dir = TempDir::new("same-ms");
    let db = dir.db("opencode");
    let writer = create_fixture_db(&db, true);
    insert_session(&writer, "s1", base(), None, base());
    let mut reader = OpenCodeReader::new(db.clone(), since());
    reader.read_since(since()).expect("the week reads");

    insert_answer(
        &writer,
        "slow",
        "s1",
        "assistant",
        base() + 10,
        base() + 10,
        &answer_data(base() + 10, None, "claude-opus-5-5", 0, 1),
    );
    insert_answer(
        &writer,
        "fast",
        "s1",
        "assistant",
        base() + 20,
        base() + 30,
        &answer_data(base() + 20, Some(base() + 30), "claude-opus-5-5", 0, 1),
    );
    reader.read_new().expect("both answers read");
    writer
        .execute(
            "update session_message set time_updated = ?2, data = ?3 where id = ?1",
            params![
                "slow",
                base() + 30,
                answer_data(base() + 10, Some(base() + 30), "claude-opus-5-5", 0, 1_000)
            ],
        )
        .expect("the slow answer completes in the newest millisecond");

    let rows = reader.read_new().expect("the completion reads");
    let slow = rows
        .answers
        .iter()
        .find(|answer| answer.message_id == "slow")
        .expect("a completion written in the same millisecond as the newest update is read");
    assert_eq!(slow.usage.output, 1_000);
    assert_eq!(slow.completed, Some(at(base() + 30)));
}

#[test]
fn an_answer_inserted_after_a_newer_one_is_read_when_stamped_at_the_mark() {
    let dir = TempDir::new("out-of-order");
    let db = dir.db("opencode");
    let writer = create_fixture_db(&db, true);
    insert_session(&writer, "s1", base(), None, base());
    let mut reader = OpenCodeReader::new(db.clone(), since());
    reader.read_since(since()).expect("the week reads");

    insert_answer(
        &writer,
        "newer",
        "s1",
        "assistant",
        base() + 20,
        base() + 20,
        &answer_data(base() + 20, Some(base() + 20), "claude-opus-5-5", 0, 1),
    );
    reader.read_new().expect("the newer answer reads");
    insert_answer(
        &writer,
        "later",
        "s1",
        "assistant",
        base() + 20,
        base() + 20,
        &answer_data(base() + 20, Some(base() + 20), "claude-opus-5-5", 0, 1_000),
    );

    let rows = reader.read_new().expect("the later answer reads");
    let later = rows
        .answers
        .iter()
        .find(|answer| answer.message_id == "later")
        .expect("an answer inserted after a newer one but stamped at the mark is read");
    assert_eq!(later.usage.output, 1_000);
}
