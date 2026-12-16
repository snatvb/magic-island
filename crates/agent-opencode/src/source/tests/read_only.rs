use super::*;

#[test]
fn the_read_only_connection_refuses_a_write() {
    let dir = TempDir::new("read-only");
    let db = dir.db("opencode");
    let writer = create_fixture_db(&db, true);
    insert_session(&writer, "s1", base(), None, base());
    drop(writer);

    let connection =
        open_read_only(&db, BUSY_TIMEOUT).expect("the connection opens the way the reader does");
    let outcome = connection.execute("insert into session_v2 (id) values ('evil')", []);
    assert!(
        outcome.is_err(),
        "a write through the reader path succeeded"
    );
}
