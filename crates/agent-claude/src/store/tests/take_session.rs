use super::*;

#[test]
fn taking_a_session_removes_its_main_and_subagent_files_only() {
    let root = TempRoot::new("take-files");
    let main = root.write("p1/s1.jsonl", &joined(&[PROMPT, END_TURN]));
    let subagent = root.write("p1/s1/subagents/a.jsonl", &joined(&[SUB_ASSISTANT]));
    let other = root.write("p2/s2.jsonl", &joined(&[PROMPT]));
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    ingest(&mut store, &main);
    ingest(&mut store, &subagent);
    ingest(&mut store, &other);
    let taken = store.take_session("s1").expect("s1 was ingested");
    assert_eq!(taken.id(), "s1");
    assert_eq!(taken.message_count(), 2);
    let remaining: Vec<&str> = store.sessions().map(|session| session.id()).collect();
    assert_eq!(remaining, ["s2"]);
    let tracked: Vec<&str> = store
        .files
        .values()
        .map(|tracked| tracked.session_id.as_str())
        .collect();
    assert_eq!(tracked, ["s2"]);
}

#[test]
fn a_response_owned_by_a_taken_session_is_ignored_in_a_later_session() {
    let root = TempRoot::new("take-then-duplicate");
    let s1 = root.write("p1/s1.jsonl", &joined(&[EXPENSIVE]));
    let s2 = root.write("p1/s2.jsonl", &joined(&[EXPENSIVE]));
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    ingest(&mut store, &s1);
    let taken = store.take_session("s1").expect("s1 was ingested");
    ingest(&mut store, &s2);
    assert_eq!(taken.message_count(), 1);
    assert_eq!(main_session(&store, "s2").message_count(), 0);
}

#[test]
fn taking_an_unknown_session_changes_nothing() {
    let root = TempRoot::new("take-unknown");
    let s1 = root.write("p1/s1.jsonl", &joined(&[EXPENSIVE]));
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    ingest(&mut store, &s1);
    assert!(store.take_session("missing").is_none());
    assert_eq!(main_session(&store, "s1").message_count(), 1);
    assert_eq!(store.files.len(), 1);
}
