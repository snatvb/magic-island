use super::*;

#[test]
fn a_subagent_meta_file_names_the_stream_and_its_model() {
    let root = TempRoot::new("ingest-meta-name");
    let sub = root.write("p1/s1/subagents/agent-a1.jsonl", &joined(&[PROMPT]));
    root.write(
        "p1/s1/subagents/agent-a1.meta.json",
        r#"{"agentType":"general","description":"44 Usage window UX fixes","model":"opus","worktreePath":"J:\\x","toolUseId":"t1","finished":false}"#,
    );
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    assert!(ingest(&mut store, &sub));
    assert_eq!(
        main_session(&store, "s1").subagent_meta("agent-a1"),
        Some(&SubagentMeta {
            description: Some("44 Usage window UX fixes".to_string()),
            model: Some("opus".to_string()),
            finished: false,
        })
    );
    let running = main_session(&store, "s1").running_subagents(at(9));
    assert_eq!(running.len(), 1);
    assert_eq!(running[0].agent, "agent-a1");
    assert_eq!(running[0].name, "44 Usage window UX fixes");
    assert_eq!(running[0].model, Some("opus"));
    assert_eq!(running[0].running_since, at(0));
}

#[test]
fn a_missing_or_broken_meta_file_is_not_an_error() {
    let root = TempRoot::new("ingest-meta-broken");
    let sub = root.write(
        "p1/s1/subagents/agent-a1.jsonl",
        &joined(&[PROMPT, TOOL_USE]),
    );
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    assert!(ingest(&mut store, &sub));
    assert_eq!(
        main_session(&store, "s1").subagent_meta("agent-a1"),
        Some(&SubagentMeta::default())
    );
    assert_eq!(
        main_session(&store, "s1").running_subagents(at(9))[0].name,
        "subagent"
    );
    root.write("p1/s1/subagents/agent-a1.meta.json", "{ not json");
    assert!(!ingest(&mut store, &sub));
    assert_eq!(
        main_session(&store, "s1").subagent_meta("agent-a1"),
        Some(&SubagentMeta::default())
    );
    assert_eq!(
        main_session(&store, "s1").running_subagents(at(9))[0].name,
        "subagent"
    );
}

#[test]
fn a_meta_file_marking_finished_drops_the_subagent_on_reread() {
    let root = TempRoot::new("ingest-meta-finished");
    let sub = root.write(
        "p1/s1/subagents/agent-a1.jsonl",
        &joined(&[PROMPT, TOOL_USE]),
    );
    root.write(
        "p1/s1/subagents/agent-a1.meta.json",
        r#"{"description":"work"}"#,
    );
    let mut store = SessionStore::new(root.path.clone(), Vec::new());
    ingest(&mut store, &sub);
    assert_eq!(main_session(&store, "s1").running_subagents(at(9)).len(), 1);
    let meta = root.write(
        "p1/s1/subagents/agent-a1.meta.json",
        r#"{"description":"work","finished":true}"#,
    );
    assert!(ingest(&mut store, &meta));
    assert!(
        main_session(&store, "s1")
            .running_subagents(at(9))
            .is_empty()
    );
    root.write(
        "p1/s1/subagents/agent-a1.meta.json",
        r#"{"description":"work","finished":false}"#,
    );
    assert!(ingest(&mut store, &sub));
    assert_eq!(main_session(&store, "s1").running_subagents(at(9)).len(), 1);
}
