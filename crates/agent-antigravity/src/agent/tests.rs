use std::path::Path;

use chrono::{DateTime, Utc};
use magic_island_domain::agent::{ChangeKind, ReadWindow};

use super::*;
use crate::test_support::{DbFixture, TempRoot, set_modified, step_metadata};

fn at(seconds: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(seconds, 0).unwrap()
}

#[test]
fn the_watch_takes_only_created_or_changed_databases_and_transcripts() {
    let rows: [(ChangeKind, &str, bool); 6] = [
        (
            ChangeKind::Create,
            "/h/antigravity/conversations/a.db",
            true,
        ),
        (
            ChangeKind::Modify,
            "/h/antigravity-cli/conversations/a.db-wal",
            true,
        ),
        (
            ChangeKind::Other,
            "/h/antigravity/conversations/a.db",
            false,
        ),
        (
            ChangeKind::Modify,
            "/h/antigravity/conversations/a.db-shm",
            false,
        ),
        (ChangeKind::Create, "/h/elsewhere/a.db", false),
        (
            ChangeKind::Modify,
            "/h/antigravity/brain/a/.system_generated/logs/transcript.jsonl",
            true,
        ),
    ];
    let agent = AntigravityAgent::new(PathBuf::from("/h"));
    let watch = agent.watch();
    for (kind, path, expected) in rows {
        assert_eq!((watch.filter)(kind, Path::new(path)), expected, "{path}");
    }
}

#[test]
fn a_read_window_reads_only_conversations_changed_since_it() {
    let root = TempRoot::new("agent-window");
    let folder = root.conversations("antigravity");
    let old = folder.join("old.db");
    drop(DbFixture::default().write(&old, false));
    set_modified(&old, 100);
    let recent = folder.join("recent.db");
    drop(DbFixture::default().write(&recent, false));
    set_modified(&recent, 300);
    let mut agent = AntigravityAgent::new(root.path().to_path_buf());
    let report = agent
        .read_window(ReadWindow {
            since: at(200),
            keep_from: at(200),
        })
        .unwrap();
    assert_eq!(report.files, 1);
    let ids: Vec<&str> = agent.sessions().map(|session| session.id()).collect();
    assert_eq!(ids, vec!["recent"]);
}

#[test]
fn a_write_to_an_open_wal_is_noticed_and_read_without_a_file_event() {
    let root = TempRoot::new("agent-open-wal");
    let db = root.conversations("antigravity").join("live.db");
    let writer = DbFixture::default().write(&db, true);
    let window = ReadWindow {
        since: at(0),
        keep_from: at(0),
    };
    let mut agent = AntigravityAgent::new(root.path().to_path_buf());
    agent.read_window(window).unwrap();
    assert!(agent.polls());
    assert!(agent.unchanged());

    writer
        .execute(
            "insert into steps values (0, 14, 3, ?1)",
            [step_metadata(Some(100), None)],
        )
        .unwrap();
    assert!(!agent.unchanged());
    assert_eq!(agent.read_changes(Vec::new(), window), 1);
    assert!(agent.unchanged());
    let running: Vec<_> = agent
        .sessions()
        .map(|session| session.turn().running_since(at(101)))
        .collect();
    assert_eq!(running, vec![Some(at(100))]);
}
