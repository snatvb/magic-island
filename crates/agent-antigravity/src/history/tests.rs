use std::path::PathBuf;

use chrono::{DateTime, Utc};
use magic_island_domain::agent::{AgentSpec, HistoryRequest};
use magic_island_domain::session::Session;

use crate::spec::AntigravitySpec;
use crate::test_support::{DbFixture, TempRoot, set_modified};

fn at(seconds: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(seconds, 0).unwrap()
}

fn write_at(folder: PathBuf, id: &str, modified: u64) {
    let db = folder.join(format!("{id}.db"));
    drop(DbFixture::default().write(&db, false));
    set_modified(&db, modified);
}

#[test]
fn history_visits_one_session_per_conversation_newest_first() {
    let root = TempRoot::new("history-order");
    write_at(root.conversations("antigravity"), "a", 100);
    write_at(root.conversations("antigravity"), "c", 200);
    write_at(root.conversations("antigravity-cli"), "b", 300);
    write_at(root.conversations("antigravity-cli"), "a", 50);
    let spec = AntigravitySpec::new(root.path().to_path_buf());
    let rows: [(i64, Vec<&str>); 2] = [(0, vec!["b", "c", "a"]), (150, vec!["b", "c"])];
    for (since, expected) in rows {
        let mut history = spec
            .history(HistoryRequest {
                since: at(since),
                cover: None,
            })
            .unwrap();
        assert!(!history.absent);
        let mut ids = Vec::new();
        history
            .walk
            .visit_all(&mut |session: &Session| ids.push(session.id().to_string()))
            .unwrap();
        assert_eq!(ids, expected, "since {since}");
    }
}

#[test]
fn history_of_a_missing_home_is_absent_and_empty() {
    let root = TempRoot::new("history-absent");
    let spec = AntigravitySpec::new(root.path().join("missing"));
    let history = spec
        .history(HistoryRequest {
            since: at(0),
            cover: None,
        })
        .unwrap();
    assert!(history.absent);
    assert_eq!(history.walk.next_modified(), None);
}
