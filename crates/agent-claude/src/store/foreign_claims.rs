use super::*;
use std::fs;

fn response(message_id: &str, request_id: &str) -> String {
    format!(
        r#"{{"type":"assistant","timestamp":"2026-11-30T10:00:05.000Z","requestId":"{request_id}","message":{{"id":"{message_id}","model":"claude-opus-5-5","stop_reason":"end_turn","usage":{{"input_tokens":1000,"output_tokens":0}}}}}}"#
    )
}

fn write_log(root: &Path, relative: &str, line: &str) -> PathBuf {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, format!("{line}\n")).unwrap();
    path
}

#[test]
fn a_claimed_response_is_ignored_in_a_later_file_and_others_still_count() {
    let root = std::env::temp_dir().join(format!(
        "magic-island-store-foreign-claims-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    let copy = write_log(&root, "p1/s1.jsonl", &response("msg_1", "req_1"));
    let fresh = write_log(&root, "p1/s2.jsonl", &response("msg_2", "req_2"));
    let mut store = SessionStore::new(root.clone(), Vec::new());
    store.claim_foreign(HashSet::from([response_key("msg_1", Some("req_1"))]));
    store.ingest(&copy).unwrap();
    store.ingest(&fresh).unwrap();
    let counted = |id: &str| {
        store
            .sessions()
            .find(|session| session.id() == id)
            .expect("session ingested")
            .message_count()
    };
    let owners = store.owner_map_len();
    let _ = fs::remove_dir_all(&root);
    assert_eq!(counted("s1"), 0);
    assert_eq!(counted("s2"), 1);
    assert_eq!(owners, 2);
}

#[test]
fn file_paths_and_owned_keys_list_what_was_read() {
    let root = std::env::temp_dir().join(format!(
        "magic-island-store-cover-keys-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    let path = write_log(&root, "p1/s1.jsonl", &response("msg_1", "req_1"));
    let mut store = SessionStore::new(root.clone(), Vec::new());
    store.ingest(&path).unwrap();
    let paths = store.file_paths();
    let keys = store.owned_keys();
    let _ = fs::remove_dir_all(&root);
    assert_eq!(paths, HashSet::from([path]));
    assert_eq!(keys, HashSet::from([response_key("msg_1", Some("req_1"))]));
}
