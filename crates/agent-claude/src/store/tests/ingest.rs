use super::*;

#[test]
fn new_store_has_root_and_zero_stats() {
    let root = TempRoot::new("new-store");
    let store = SessionStore::new(root.path.clone(), Vec::new());
    assert_eq!(store.root(), root.path.as_path());
    assert_eq!(
        store.stats(),
        IngestStats {
            lines: 0,
            skipped_lines: 0
        }
    );
    assert_eq!(store.sessions().count(), 0);
}

#[test]
fn filtered_file_is_ingested_as_a_hidden_session_with_its_money() {
    let root = TempRoot::new("ingest-hidden");
    let path = root.write(
        "C--temp-t3code-claude-title-abc/s1.jsonl",
        &joined(&[PROMPT, EXPENSIVE]),
    );
    let mut store = SessionStore::new(root.path.clone(), vec![TITLE_FILTER.to_string()]);
    assert!(ingest(&mut store, &path));
    assert_eq!(store.sessions().count(), 1);
    assert_eq!(store.stats().lines, 2);
    let session = main_session(&store, "s1");
    assert!(session.hidden());
    assert!(
        within(total_cost(&store), 4.0),
        "a filtered folder must still bring its money: {:?}",
        total_cost(&store)
    );
}

#[test]
fn a_file_outside_the_filters_marks_the_session_visible() {
    let root = TempRoot::new("ingest-visible");
    let path = root.write("p1/s1.jsonl", &joined(&[PROMPT]));
    let mut store = SessionStore::new(root.path.clone(), vec![TITLE_FILTER.to_string()]);
    assert!(ingest(&mut store, &path));
    assert!(!main_session(&store, "s1").hidden());
}

#[test]
fn a_subagent_meta_in_a_filtered_folder_marks_its_session_hidden() {
    let root = TempRoot::new("ingest-hidden-meta");
    let slug = "C--temp-t3code-claude-title-abc";
    let main = root.write(&format!("{slug}/s1.jsonl"), &joined(&[PROMPT]));
    let meta = root.write(
        &format!("{slug}/s1/subagents/a1.meta.json"),
        r#"{"description":"title work"}"#,
    );
    let mut store = SessionStore::new(root.path.clone(), vec![TITLE_FILTER.to_string()]);
    assert!(ingest(&mut store, &main));
    assert!(ingest(&mut store, &meta));
    assert!(main_session(&store, "s1").hidden());
}

#[test]
fn not_a_log_file_is_not_ingested_and_nothing_is_read() {
    let root = TempRoot::new("ingest-notalog");
    let path = root.write("p1/notes.txt", &joined(&[PROMPT, TOOL_USE]));
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    assert!(!ingest(&mut store, &path));
    assert_eq!(store.sessions().count(), 0);
    assert_eq!(store.stats().lines, 0);
}

#[test]
fn main_lines_create_a_running_session() {
    let root = TempRoot::new("ingest-open");
    let path = root.write("p1/s1.jsonl", &joined(&[PROMPT, TOOL_USE]));
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    assert!(ingest(&mut store, &path));
    assert_eq!(store.sessions().count(), 1);
    let session = main_session(&store, "s1");
    assert_eq!(session.provider(), Provider::Claude);
    assert_eq!(session.message_count(), 1);
    assert_eq!(session.turn().running_since(at(6)), Some(at(0)));
}

#[test]
fn closing_assistant_ends_the_turn() {
    let root = TempRoot::new("ingest-close");
    let path = root.write("p1/s1.jsonl", &joined(&[PROMPT, TOOL_USE]));
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    ingest(&mut store, &path);
    root.append("p1/s1.jsonl", &format!("{END_TURN}\n"));
    assert!(ingest(&mut store, &path));
    let session = main_session(&store, "s1");
    assert_eq!(session.message_count(), 2);
    assert_eq!(session.turn().running_since(at(10)), None);
}

#[test]
fn unchanged_file_is_not_ingested_again() {
    let root = TempRoot::new("ingest-unchanged");
    let path = root.write("p1/s1.jsonl", &joined(&[PROMPT, TOOL_USE]));
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    assert!(ingest(&mut store, &path));
    assert!(!ingest(&mut store, &path));
}

#[test]
fn subagent_file_joins_the_same_session() {
    let root = TempRoot::new("ingest-sub");
    let main = root.write("p1/s1.jsonl", &joined(&[PROMPT, TOOL_USE, END_TURN]));
    let sub = root.write("p1/s1/subagents/a1.jsonl", &joined(&[SUB_ASSISTANT]));
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    ingest(&mut store, &main);
    assert!(ingest(&mut store, &sub));
    assert_eq!(store.sessions().count(), 1);
    assert_eq!(main_session(&store, "s1").message_count(), 3);
}

#[test]
fn broken_line_is_skipped_and_counted() {
    let root = TempRoot::new("ingest-broken");
    let path = root.write("p1/s1.jsonl", &joined(&[PROMPT, BROKEN, TOOL_USE]));
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    assert!(ingest(&mut store, &path));
    assert_eq!(
        store.stats(),
        IngestStats {
            lines: 3,
            skipped_lines: 1
        }
    );
    assert_eq!(main_session(&store, "s1").message_count(), 1);
    assert_eq!(
        main_session(&store, "s1").turn().running_since(at(6)),
        Some(at(0))
    );
}

#[test]
fn empty_lines_are_not_counted() {
    let root = TempRoot::new("ingest-empty-line");
    let path = root.write("p1/s1.jsonl", &format!("{PROMPT}\n\n{TOOL_USE}\n"));
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    ingest(&mut store, &path);
    assert_eq!(store.stats().lines, 2);
    assert_eq!(store.stats().skipped_lines, 0);
}

#[test]
fn main_restart_clears_main_but_keeps_subagent() {
    let root = TempRoot::new("ingest-restart");
    let main = root.write("p1/s1.jsonl", &joined(&[PROMPT, TOOL_USE]));
    let sub = root.write("p1/s1/subagents/a1.jsonl", &joined(&[SUB_ASSISTANT]));
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    ingest(&mut store, &main);
    ingest(&mut store, &sub);
    assert_eq!(main_session(&store, "s1").message_count(), 2);
    let truncated = root.write("p1/s1.jsonl", &joined(&[PROMPT]));
    assert_eq!(truncated, main);
    assert!(ingest(&mut store, &main));
    let session = main_session(&store, "s1");
    assert_eq!(session.message_count(), 1);
    assert_eq!(session.model(), None);
    assert_eq!(session.turn().running_since(at(1)), Some(at(0)));
}

#[test]
fn subagent_is_reread_after_main_restart() {
    let root = TempRoot::new("ingest-sub-reread");
    let main = root.write("p1/s1.jsonl", &joined(&[PROMPT, TOOL_USE]));
    let sub = root.write("p1/s1/subagents/a1.jsonl", &joined(&[SUB_ASSISTANT]));
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    ingest(&mut store, &main);
    ingest(&mut store, &sub);
    store
        .ingest(&root.write("p1/s1.jsonl", &joined(&[PROMPT])))
        .unwrap();
    let before = store.stats().lines;
    assert!(ingest(&mut store, &sub));
    assert_eq!(store.stats().lines, before + 1);
    assert_eq!(main_session(&store, "s1").message_count(), 1);
}

#[test]
fn missing_file_is_an_error_then_store_recovers() {
    let root = TempRoot::new("ingest-missing");
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    let missing = root.path.join("p1/missing.jsonl");
    let error = store.ingest(&missing).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    let path = root.write("p1/s1.jsonl", &joined(&[PROMPT]));
    assert!(ingest(&mut store, &path));
    assert_eq!(main_session(&store, "s1").message_count(), 0);
}

#[test]
fn missing_file_creates_no_session() {
    let root = TempRoot::new("ingest-missing-nosession");
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    let missing = root.path.join("p1/s1.jsonl");
    assert!(store.ingest(&missing).is_err());
    assert_eq!(store.sessions().count(), 0);
}

#[test]
fn main_restart_does_not_reread_other_sessions() {
    let root = TempRoot::new("ingest-restart-isolation");
    let s1_main = root.write("p1/s1.jsonl", &joined(&[PROMPT, TOOL_USE]));
    let s1_sub = root.write("p1/s1/subagents/a1.jsonl", &joined(&[SUB_ASSISTANT]));
    let s2_main = root.write("p2/s2.jsonl", &joined(&[PROMPT, TOOL_USE]));
    let s2_sub = root.write("p2/s2/subagents/b1.jsonl", &joined(&[SUB_ASSISTANT]));
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    ingest(&mut store, &s1_main);
    ingest(&mut store, &s1_sub);
    ingest(&mut store, &s2_main);
    ingest(&mut store, &s2_sub);
    root.write("p1/s1.jsonl", &joined(&[PROMPT]));
    ingest(&mut store, &s1_main);
    let before = store.stats().lines;
    assert!(!ingest(&mut store, &s2_sub));
    assert_eq!(store.stats().lines, before);
}

#[test]
fn subagent_messages_count_once_after_main_restart() {
    let root = TempRoot::new("ingest-sub-once");
    let main = root.write("p1/s1.jsonl", &joined(&[PROMPT, TOOL_USE]));
    let sub_lines: Vec<String> = (1..=20)
        .map(|n| SUB_NUMBERED.replace("{}", &n.to_string()))
        .collect();
    let sub_content: String = sub_lines.iter().map(|line| format!("{line}\n")).collect();
    let sub = root.write("p1/s1/subagents/a1.jsonl", &sub_content);
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    ingest(&mut store, &main);
    ingest(&mut store, &sub);
    assert_eq!(main_session(&store, "s1").message_count(), 21);
    root.write("p1/s1.jsonl", &joined(&[PROMPT]));
    ingest(&mut store, &main);
    assert!(ingest(&mut store, &sub));
    assert_eq!(main_session(&store, "s1").message_count(), 20);
}

#[test]
fn restart_with_no_lines_is_reported() {
    let root = TempRoot::new("ingest-restart-empty");
    let path = root.write("p1/s1.jsonl", &joined(&[PROMPT, TOOL_USE]));
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    assert!(ingest(&mut store, &path));
    root.write("p1/s1.jsonl", "");
    assert!(ingest(&mut store, &path));
    assert_eq!(main_session(&store, "s1").message_count(), 0);
}
