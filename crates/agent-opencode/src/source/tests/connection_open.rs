use super::*;

#[test]
fn a_connection_open_costs_less_than_a_millisecond() {
    let dir = TempDir::new("open-cost");
    let db = dir.db("opencode");
    let writer = create_fixture_db(&db, true);
    insert_session(&writer, "s1", base(), None, base());
    insert_answer(
        &writer,
        "m1",
        "s1",
        "assistant",
        base(),
        base(),
        &answer_data(base(), Some(base()), "claude-opus-5-5", 1, 0),
    );
    drop(writer);

    for _ in 0..3 {
        let connection = open_read_only(&db, BUSY_TIMEOUT).expect("the fixture opens");
        let rows: i64 = connection
            .query_row("select count(*) from session_message", [], |row| row.get(0))
            .expect("the warm-up query reads");
        assert_eq!(rows, 1);
    }
    const BATCH_OPENS: usize = 20;
    const BATCHES: usize = 5;
    const OPEN_BUDGET: Duration = Duration::from_millis(1);

    let mut fastest_open = Duration::MAX;
    for _ in 0..BATCHES {
        let started = Instant::now();
        for _ in 0..BATCH_OPENS {
            drop(open_read_only(&db, BUSY_TIMEOUT).expect("the fixture opens"));
        }
        fastest_open = fastest_open.min(started.elapsed() / BATCH_OPENS as u32);
    }
    eprintln!("k5a: a read-only connection open costs {fastest_open:?}");

    let started = Instant::now();
    for _ in 0..100 {
        let connection = open_read_only(&db, BUSY_TIMEOUT).expect("the fixture opens");
        let rows: i64 = connection
            .query_row("select count(*) from session_message", [], |row| row.get(0))
            .expect("the query reads");
        assert_eq!(rows, 1);
        drop(connection);
    }
    let per_read = started.elapsed() / 100;
    eprintln!("k5a: open plus one query costs {per_read:?}");
    assert!(fastest_open < OPEN_BUDGET, "{fastest_open:?}");
}
