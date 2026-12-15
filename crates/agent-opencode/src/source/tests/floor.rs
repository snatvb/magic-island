use super::*;

#[test]
fn the_floor_rereads_a_slow_answer_that_completed_after_the_newest_one() {
    let dir = TempDir::new("floor");
    let db = dir.db("opencode");
    let connection = create_fixture_db(&db, true);
    insert_session(
        &connection,
        "s1",
        ms("2026-11-25T10:00:00Z"),
        None,
        ms("2026-11-25T10:40:00Z"),
    );
    insert_answer(
        &connection,
        "m-old",
        "s1",
        "assistant",
        ms("2026-11-25T10:00:00Z"),
        ms("2026-11-25T10:00:10Z"),
        &answer_data(ms("2026-11-25T10:00:00Z"), None, "claude-opus-5-5", 1, 0),
    );
    insert_answer(
        &connection,
        "m-new",
        "s1",
        "assistant",
        ms("2026-11-25T10:20:00Z"),
        ms("2026-11-25T10:20:30Z"),
        &answer_data(
            ms("2026-11-25T10:20:00Z"),
            Some(ms("2026-11-25T10:20:30Z")),
            "claude-opus-5-5",
            1,
            0,
        ),
    );

    let mut reader = OpenCodeReader::new(db.clone(), since());
    reader.read_since(since()).expect("the week reads");

    insert_answer(
        &connection,
        "m-later",
        "s1",
        "assistant",
        ms("2026-11-25T10:30:00Z"),
        ms("2026-11-25T10:30:30Z"),
        &answer_data(
            ms("2026-11-25T10:30:00Z"),
            Some(ms("2026-11-25T10:30:30Z")),
            "claude-opus-5-5",
            1,
            0,
        ),
    );
    let middle = reader.read_new().expect("the later answer reads");
    assert_eq!(message_ids(&middle.answers), ["m-new", "m-later"]);

    connection
        .execute(
            "update session_message set data = ?1, time_updated = ?2 where id = 'm-old'",
            params![
                answer_data(
                    ms("2026-11-25T10:00:00Z"),
                    Some(ms("2026-11-25T10:40:00Z")),
                    "claude-opus-5-5",
                    1,
                    0
                ),
                ms("2026-11-25T10:40:00Z"),
            ],
        )
        .expect("the old answer completes");
    let rows = reader.read_new().expect("the old answer reads again");

    assert_eq!(message_ids(&rows.answers), ["m-old", "m-later"]);
    let old = rows
        .answers
        .iter()
        .find(|answer| answer.message_id == "m-old")
        .expect("the slow answer is read");
    assert_eq!(old.completed, Some(utc("2026-11-25T10:40:00Z")));
}

#[test]
fn completed_answers_are_not_remembered() {
    let dir = TempDir::new("remembered");
    let db = dir.db("opencode");
    let connection = create_fixture_db(&db, true);
    insert_session(
        &connection,
        "s1",
        ms("2026-11-25T10:00:00Z"),
        None,
        ms("2026-11-25T10:40:00Z"),
    );
    for minute in 0..30 {
        let at = ms(&format!("2026-11-25T10:{minute:02}:00Z"));
        insert_answer(
            &connection,
            &format!("m{minute}"),
            "s1",
            "assistant",
            at,
            at + 1000,
            &answer_data(at, Some(at + 1000), "claude-opus-5-5", 1, 0),
        );
    }
    let mut reader = OpenCodeReader::new(db.clone(), since());
    reader.read_since(since()).expect("the week reads");
    assert!(reader.streaming.is_empty());
    assert_eq!(reader.floor(), ms("2026-11-25T10:29:00Z"));
}

#[test]
fn an_answer_still_streaming_after_an_hour_no_longer_holds_the_floor() {
    let dir = TempDir::new("abandoned");
    let db = dir.db("opencode");
    let connection = create_fixture_db(&db, true);
    insert_session(
        &connection,
        "s1",
        ms("2026-11-25T08:00:00Z"),
        None,
        ms("2026-11-25T10:40:00Z"),
    );
    insert_answer(
        &connection,
        "m-dead",
        "s1",
        "assistant",
        ms("2026-11-25T08:00:00Z"),
        ms("2026-11-25T08:00:10Z"),
        &answer_data(ms("2026-11-25T08:00:00Z"), None, "claude-opus-5-5", 1, 0),
    );
    insert_answer(
        &connection,
        "m-live",
        "s1",
        "assistant",
        ms("2026-11-25T10:00:00Z"),
        ms("2026-11-25T10:00:30Z"),
        &answer_data(
            ms("2026-11-25T10:00:00Z"),
            Some(ms("2026-11-25T10:00:30Z")),
            "claude-opus-5-5",
            1,
            0,
        ),
    );
    let mut reader = OpenCodeReader::new(db.clone(), since());
    reader.read_since(since()).expect("the week reads");
    assert!(reader.streaming.is_empty());
    assert_eq!(reader.floor(), ms("2026-11-25T10:00:00Z"));
}
