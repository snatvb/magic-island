use std::path::Path;

use chrono::{DateTime, Utc};
use magic_island_domain::agent::{ChangeKind, ReadWindow};

use super::*;
use crate::test_support::{DbFixture, TempRoot, set_modified};

fn at(seconds: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(seconds, 0).unwrap()
}

#[test]
fn the_watch_takes_only_created_or_changed_db_and_wal_files() {
    let rows: [(ChangeKind, &str, bool); 5] = [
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
