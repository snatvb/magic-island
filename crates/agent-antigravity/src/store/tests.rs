use std::fs;
use std::path::PathBuf;

use super::*;

type OrderRow = (
    &'static str,
    [(&'static str, &'static str, u64); 2],
    &'static str,
);
use crate::test_support::{CallSpec, DbFixture, TempRoot, call_data, modified_at, set_modified};

fn write_conversation(root: &TempRoot, product: &str, model: &str, modified: u64) -> PathBuf {
    let db = root.conversations(product).join("same.db");
    drop(
        DbFixture::default()
            .call(
                1,
                call_data(CallSpec {
                    steps: &[],
                    model: Some(model),
                    label: None,
                    usage: None,
                }),
            )
            .write(&db, false),
    );
    set_modified(&db, modified);
    db
}

fn model_of(store: &ConversationStore, id: &str) -> Option<String> {
    store
        .sessions()
        .find(|session| session.id() == id)
        .and_then(|session| session.model().map(str::to_owned))
}

#[test]
fn the_later_changed_file_of_a_repeated_id_is_the_one_kept() {
    let rows: [OrderRow; 2] = [
        (
            "the later file ingested second",
            [
                ("antigravity", "old", 1000),
                ("antigravity-cli", "new", 2000),
            ],
            "new",
        ),
        (
            "the later file ingested first",
            [
                ("antigravity-cli", "new", 2000),
                ("antigravity", "old", 1000),
            ],
            "new",
        ),
    ];
    for (name, order, expected) in rows {
        let root = TempRoot::new("store-repeated");
        let mut store = ConversationStore::default();
        for (product, model, modified) in order {
            let db = write_conversation(&root, product, model, modified);
            store.ingest(&db).unwrap();
        }
        assert_eq!(
            model_of(&store, "same").as_deref(),
            Some(expected),
            "{name}"
        );
    }
}

#[test]
fn a_file_that_changes_later_takes_over_the_repeated_id() {
    let root = TempRoot::new("store-takeover");
    let mut store = ConversationStore::default();
    let desktop = write_conversation(&root, "antigravity", "old", 1000);
    let cli = write_conversation(&root, "antigravity-cli", "new", 2000);
    store.ingest(&desktop).unwrap();
    store.ingest(&cli).unwrap();
    fs::remove_file(&desktop).unwrap();
    let rewritten = write_conversation(&root, "antigravity", "newer", 3000);
    assert_eq!(rewritten, desktop);
    store.ingest(&desktop).unwrap();
    assert_eq!(model_of(&store, "same").as_deref(), Some("newer"));
}

#[test]
fn a_warning_is_handed_out_once() {
    let root = TempRoot::new("store-warning");
    let db = root.conversations("antigravity").join("warn.db");
    drop(
        DbFixture::default()
            .step(
                1,
                15,
                3,
                crate::test_support::step_metadata(Some(101), Some(105)),
            )
            .call(
                1,
                call_data(CallSpec {
                    steps: &[1],
                    model: None,
                    label: None,
                    usage: None,
                }),
            )
            .write(&db, false),
    );
    let mut store = ConversationStore::default();
    store.ingest(&db).unwrap();
    assert!(store.take_warning().is_some());
    set_modified(&db, 5000);
    store.ingest(&db).unwrap();
    assert_eq!(store.take_warning(), None);
}

#[test]
fn a_forgotten_conversation_is_read_again_without_a_file_change() {
    let root = TempRoot::new("store-forgotten");
    let db = write_conversation(&root, "antigravity", "m", 1000);
    let mut store = ConversationStore::default();
    store.ingest(&db).unwrap();
    let now = DateTime::<Utc>::from(modified_at(9000));
    assert_eq!(store.forget_inactive(now, now), 1);
    store.ingest(&db).unwrap();
    assert_eq!(model_of(&store, "same").as_deref(), Some("m"));
}
