use super::*;
use magic_island_agent_opencode::OpenCodeSpec;
use std::sync::mpsc::RecvTimeoutError;

#[test]
fn a_week_without_opencode_activity_stores_no_sessions() {
    let root = TempRoot::new("opencode-history");
    let db = opencode_db_in(&root);
    let connection = magic_island_agent_opencode::fixtures::create_fixture_db(&db, true);
    connection.execute_batch("begin").expect("the batch starts");
    for session in 0..1_500_i64 {
        let at = ms("2026-06-01T00:00:00Z") + session * 3_600_000;
        magic_island_agent_opencode::fixtures::insert_session(
            &connection,
            &format!("old{session}"),
            at,
            Some(at + 60_000),
            at + 60_000,
        );
    }
    connection
        .execute_batch("commit;")
        .expect("the batch commits");
    drop(connection);
    let mut source = opencode_source(&root, &db, "2026-11-25T10:05:00Z");
    source.cold_scan().expect("the scan succeeds");
    let after_cold = source.sessions().count();

    source.read_all_agents();

    let after_first_tick = source.sessions().count();
    assert_eq!(
        (after_cold, after_first_tick),
        (0, 0),
        "with no session updated this week, the first read_new must not read every session_v2 row ever written"
    );
}

#[test]
fn a_write_to_the_wal_file_reaches_the_loop_as_an_opencode_change() {
    let root = TempRoot::new("opencode-wal-notify");
    let db = opencode_db_in(&root);
    let (events, receiver) = mpsc::channel::<DataEvent>();
    let spec = OpenCodeSpec::new(db.clone()).open().watch();
    let watcher =
        attach_watch(Provider::OpenCode, &spec, events).expect("the database folder is watched");
    let wal = root.path.join("opencode.db-wal");

    let deadline = Instant::now() + Duration::from_secs(10);
    let mut byte = 0_u8;
    let seen = loop {
        byte = byte.wrapping_add(1);
        fs::write(&wal, [byte]).expect("the wal file is written");
        match receiver.recv_timeout(Duration::from_millis(100)) {
            Ok(event) => break event,
            Err(RecvTimeoutError::Disconnected) => panic!("the event channel is gone"),
            Err(RecvTimeoutError::Timeout) if Instant::now() >= deadline => {
                panic!("no OpenCode change event arrived for the wal file")
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
    };
    assert!(
        matches!(
            seen,
            DataEvent::Changed {
                provider: Provider::OpenCode,
                ..
            }
        ),
        "{seen:?}"
    );
    drop(watcher);
}
