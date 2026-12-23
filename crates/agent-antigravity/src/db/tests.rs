use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::ErrorCode;

use super::*;
use crate::conversation;
use crate::layout::wal_path;
use crate::test_support::{CallSpec, DbFixture, TempRoot, call_data, step_metadata};

const PROMPT: i64 = 14;
const ANSWER: i64 = 15;
const DONE: i64 = 3;

fn one_answer() -> DbFixture {
    DbFixture::default()
        .step(1, PROMPT, DONE, step_metadata(Some(100), None))
        .step(2, ANSWER, DONE, step_metadata(Some(101), Some(105)))
        .call(
            2,
            call_data(CallSpec {
                steps: &[2],
                model: Some("m"),
                label: None,
                usage: Some([10, 20, 0, 0]),
            }),
        )
}

fn listing(folder: &Path) -> Vec<PathBuf> {
    let mut names: Vec<PathBuf> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    names.sort();
    names
}

#[test]
fn a_live_writer_wal_content_is_seen_by_a_read() {
    let root = TempRoot::new("db-live");
    let db = root.conversations("antigravity").join("live.db");
    let writer = one_answer().write(&db, true);
    assert!(wal_path(&db).exists());
    let loaded = conversation::load(&db, "live").unwrap().unwrap();
    assert_eq!(loaded.session.message_count(), 1);
    drop(writer);
}

#[test]
fn a_closed_wal_database_is_read_without_creating_or_changing_files() {
    let root = TempRoot::new("db-immutable");
    let folder = root.conversations("antigravity");
    let db = folder.join("closed.db");
    drop(one_answer().write(&db, true));
    assert!(!wal_path(&db).exists());
    let listing_before = listing(&folder);
    let bytes_before = fs::read(&db).unwrap();
    let loaded = conversation::load(&db, "closed").unwrap().unwrap();
    assert_eq!(loaded.session.message_count(), 1);
    assert_eq!(listing(&folder), listing_before);
    assert_eq!(fs::read(&db).unwrap(), bytes_before);
}

#[test]
fn a_non_empty_wal_without_its_shm_is_not_read_as_immutable() {
    let root = TempRoot::new("db-busy-wal");
    let live = root.conversations("antigravity").join("live.db");
    let writer = one_answer().write(&live, true);
    let copy = root.path().join("copy");
    fs::create_dir_all(&copy).unwrap();
    let copied_db = copy.join("live.db");
    fs::copy(&live, &copied_db).unwrap();
    fs::copy(wal_path(&live), wal_path(&copied_db)).unwrap();
    let error = conversation::load(&copied_db, "live").unwrap_err();
    assert_eq!(error.sqlite_error_code(), Some(ErrorCode::CannotOpen));
    drop(writer);
}

#[test]
fn the_immutable_uri_encodes_spaces_and_windows_drives() {
    let rows: [(&str, &str); 3] = [
        (
            "/Users/me/my app/x.db",
            "file:///Users/me/my%20app/x.db?immutable=1",
        ),
        (
            "C:\\Users\\me\\x.db",
            "file:///C:/Users/me/x.db?immutable=1",
        ),
        ("/a/%b#c.db", "file:///a/%25b%23c.db?immutable=1"),
    ];
    for (path, expected) in rows {
        assert_eq!(immutable_uri(Path::new(path)), expected, "{path}");
    }
}
