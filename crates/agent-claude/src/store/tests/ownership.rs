use super::*;

#[test]
fn response_copied_into_a_later_session_is_counted_once() {
    let root = TempRoot::new("owner-first-wins");
    let s1 = root.write("p1/s1.jsonl", &joined(&[EXPENSIVE]));
    let s2 = root.write("p1/s2.jsonl", &joined(&[EXPENSIVE]));
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    ingest(&mut store, &s1);
    ingest(&mut store, &s2);
    assert_eq!(main_session(&store, "s1").message_count(), 1);
    assert_eq!(main_session(&store, "s2").message_count(), 0);
    assert!(within(total_cost(&store), 4.0), "{:?}", total_cost(&store));
}

#[test]
fn response_is_owned_by_whichever_session_was_ingested_first() {
    let root = TempRoot::new("owner-second-wins");
    let s1 = root.write("p1/s1.jsonl", &joined(&[EXPENSIVE]));
    let s2 = root.write("p1/s2.jsonl", &joined(&[EXPENSIVE]));
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    ingest(&mut store, &s2);
    ingest(&mut store, &s1);
    assert_eq!(main_session(&store, "s1").message_count(), 0);
    assert_eq!(main_session(&store, "s2").message_count(), 1);
    assert!(within(total_cost(&store), 4.0), "{:?}", total_cost(&store));
}

#[test]
fn same_message_id_with_another_request_id_is_owned_twice() {
    let root = TempRoot::new("owner-request-id");
    let s1 = root.write("p1/s1.jsonl", &joined(&[EXPENSIVE]));
    let s2 = root.write("p1/s2.jsonl", &joined(&[EXPENSIVE_REQ2]));
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    ingest(&mut store, &s1);
    ingest(&mut store, &s2);
    assert_eq!(main_session(&store, "s1").message_count(), 1);
    assert_eq!(main_session(&store, "s2").message_count(), 1);
    assert!(within(total_cost(&store), 8.0), "{:?}", total_cost(&store));
}

#[test]
fn same_key_in_main_and_subagent_of_one_session_counts_twice() {
    let root = TempRoot::new("owner-own-streams");
    let main = root.write("p1/s1.jsonl", &joined(&[EXPENSIVE]));
    let sub = root.write("p1/s1/subagents/a.jsonl", &joined(&[EXPENSIVE]));
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    ingest(&mut store, &main);
    ingest(&mut store, &sub);
    assert_eq!(main_session(&store, "s1").message_count(), 2);
    assert!(within(total_cost(&store), 8.0), "{:?}", total_cost(&store));
}

#[test]
fn owner_keeps_its_response_after_its_file_is_truncated() {
    let root = TempRoot::new("owner-truncate");
    let main = root.write("p1/s1.jsonl", &joined(&[PROMPT, EXPENSIVE]));
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    ingest(&mut store, &main);
    assert_eq!(store.owner_map_len(), 1);
    root.write("p1/s1.jsonl", &joined(&[EXPENSIVE]));
    ingest(&mut store, &main);
    assert_eq!(main_session(&store, "s1").message_count(), 1);
    assert_eq!(store.owner_map_len(), 1);
}

#[test]
fn foreign_duplicate_counts_only_as_activity() {
    let root = TempRoot::new("owner-foreign-activity");
    let s1 = root.write("p1/s1.jsonl", &joined(&[PROMPT, FOREIGN]));
    let s2 = root.write("p2/s2.jsonl", &joined(&[FOREIGN]));
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    ingest(&mut store, &s1);
    ingest(&mut store, &s2);
    let session = main_session(&store, "s2");
    assert_eq!(session.message_count(), 0);
    assert_eq!(session.turn().last_activity(), Some(at(0)));
}

#[test]
fn owner_map_holds_one_entry_per_distinct_response() {
    let root = TempRoot::new("owner-map-size");
    let first: String = (1..=1_000)
        .map(|number| format!("{}\n", SUB_NUMBERED.replace("{}", &number.to_string())))
        .collect();
    let second: String = (1_001..=2_000)
        .map(|number| format!("{}\n", SUB_NUMBERED.replace("{}", &number.to_string())))
        .collect();
    let s1 = root.write("p1/s1.jsonl", &first);
    let s2 = root.write("p2/s2.jsonl", &second);
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    ingest(&mut store, &s1);
    ingest(&mut store, &s2);
    assert_eq!(store.owner_map_len(), 2_000);
    assert_eq!(main_session(&store, "s1").message_count(), 1_000);
    assert_eq!(main_session(&store, "s2").message_count(), 1_000);
}
