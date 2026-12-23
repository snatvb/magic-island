use std::path::{Path, PathBuf};

use super::*;
use crate::test_support::modified_at;

#[test]
fn only_db_and_wal_files_directly_in_a_conversations_folder_are_conversations() {
    let rows: [(&str, bool); 6] = [
        ("/h/antigravity/conversations/a.db", true),
        ("/h/antigravity-cli/conversations/a.db-wal", true),
        ("/h/antigravity/conversations/a.db-shm", false),
        ("/h/antigravity/conversations/sub/a.db", false),
        ("/h/other/conversations/a.db", false),
        ("/h/antigravity/conversations/a.txt", false),
    ];
    for (path, expected) in rows {
        assert_eq!(is_conversation_file(Path::new(path)), expected, "{path}");
    }
}

#[test]
fn a_wal_path_names_its_database() {
    let rows: [(&str, &str); 2] = [("/x/a.db-wal", "/x/a.db"), ("/x/a.db", "/x/a.db")];
    for (path, expected) in rows {
        assert_eq!(
            database_of(Path::new(path)),
            PathBuf::from(expected),
            "{path}"
        );
    }
}

#[test]
fn the_newer_file_of_a_repeated_id_is_kept() {
    let file = |db: &str, seconds: u64| ConversationFile {
        db: PathBuf::from(db),
        id: "a".to_string(),
        modified: modified_at(seconds),
    };
    let kept = newest_per_id(vec![
        file("/h/antigravity/conversations/a.db", 10),
        file("/h/antigravity-cli/conversations/a.db", 20),
    ]);
    assert_eq!(
        kept,
        vec![file("/h/antigravity-cli/conversations/a.db", 20)]
    );
}

#[test]
fn a_transcript_names_the_database_of_its_conversation() {
    let rows: [(&str, Option<&str>); 4] = [
        (
            "/h/antigravity-cli/brain/a/.system_generated/logs/transcript.jsonl",
            Some("/h/antigravity-cli/conversations/a.db"),
        ),
        (
            "/h/antigravity/brain/a/.system_generated/logs/chunks/transcript.jsonl",
            None,
        ),
        (
            "/h/other/brain/a/.system_generated/logs/transcript.jsonl",
            None,
        ),
        ("/h/antigravity/brain/a/transcript.jsonl", None),
    ];
    for (path, expected) in rows {
        assert_eq!(
            changed_database(Path::new(path)),
            expected.map(PathBuf::from),
            "{path}"
        );
    }
}
