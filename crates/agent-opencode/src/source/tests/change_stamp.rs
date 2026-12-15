use super::*;

#[test]
fn the_change_stamp_repeats_without_a_write_and_differs_after_one() {
    let dir = TempDir::new("stamp");
    let db = dir.db("opencode");
    let _keeper = create_fixture_db(&db, false);
    let first = change_stamp(&db).expect("a running wal-mode database keeps a shm header");
    let second = change_stamp(&db).expect("the shm header is still there");
    assert_eq!(
        first, second,
        "two reads with no write in between see the same stamp"
    );

    let writer = Connection::open(&db).expect("a second connection opens");
    insert_session(&writer, "s1", base(), None, base() + 100);
    let third = change_stamp(&db).expect("the shm header is still there after the commit");
    assert_ne!(
        first, third,
        "a commit through another connection changes the stamp"
    );
}

#[test]
fn the_change_stamp_differs_after_a_write_that_reuses_a_restarted_wal() {
    let dir = TempDir::new("stamp-restart");
    let db = dir.db("opencode");
    let writer = create_fixture_db(&db, false);
    for n in 0..20 {
        insert_session(&writer, &format!("s{n}"), base(), None, base() + n);
    }
    let checkpointer = Connection::open(&db).expect("a second connection opens");
    checkpointer
        .query_row("pragma wal_checkpoint(RESTART)", [], |_| Ok(()))
        .expect("the checkpoint restarts the wal");
    let wal = dir.path.join("opencode.db-wal");
    let wal_before = fs::metadata(&wal).expect("the wal stays").len();
    let before = change_stamp(&db).expect("the shm header is there");

    insert_session(&writer, "late", base(), None, base() + 100);

    assert_eq!(
        fs::metadata(&wal).expect("the wal stays").len(),
        wal_before,
        "the write reuses the start of the restarted wal without growing it"
    );
    assert_ne!(
        before,
        change_stamp(&db).expect("the shm header is still there"),
        "a commit that leaves the wal length alone still changes the stamp"
    );
}

#[test]
fn the_change_stamp_is_none_when_the_database_has_no_shm_file() {
    let dir = TempDir::new("stamp-none");
    let db = dir.db("opencode");
    let writer = create_fixture_db(&db, false);
    drop(writer);
    assert_eq!(
        change_stamp(&db),
        None,
        "a database whose last connection closed checkpoints and removes the shm file"
    );
}

#[test]
fn a_thousand_change_stamps_are_measured() {
    let dir = TempDir::new("stamp-cost");
    let db = dir.db("opencode");
    let keeper = create_fixture_db(&db, false);
    insert_session(&keeper, "s1", base(), None, base());

    let mut runs: Vec<Duration> = Vec::new();
    for _ in 0..1_000 {
        let started = Instant::now();
        let stamp = change_stamp(&db);
        runs.push(started.elapsed());
        assert!(
            stamp.is_some(),
            "the running fixture database has a shm file"
        );
    }
    runs.sort();
    eprintln!(
        "change_stamp cost: 1 000 reads of the shm header, median {:?}, max {:?}",
        runs[500], runs[999]
    );
    assert!(
        runs[500] < Duration::from_millis(1),
        "a change stamp must cost microseconds, not a database read: median {:?}",
        runs[500]
    );
}
