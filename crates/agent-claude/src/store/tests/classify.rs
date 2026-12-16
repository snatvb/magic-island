use super::*;

#[test]
fn classifies_each_path_shape_under_the_given_filters() {
    let root = TempRoot::new("classify-table");
    let session = |session_id: &str, stream: Lane, hidden: bool| LogFile::Session {
        session_id: session_id.to_string(),
        stream,
        hidden,
    };
    let rows: [(&str, &[&str], LogFile); 14] = [
        ("p1/s1.jsonl", &[], session("s1", Lane::Main, false)),
        (
            "p1/s1/subagents/a1.jsonl",
            &[],
            session("s1", Lane::Subagent("a1".to_string()), false),
        ),
        (
            "C--Users-x-AppData-Local-Temp-t3code-claude-title-abc/s1.jsonl",
            &[TITLE_FILTER],
            session("s1", Lane::Main, true),
        ),
        (
            "x-T3CODE-CLAUDE-TITLE-y/s1.jsonl",
            &[TITLE_FILTER],
            session("s1", Lane::Main, false),
        ),
        ("p1/s1.jsonl", &[""], session("s1", Lane::Main, false)),
        (
            "p1/s1/subagents/agent-a1.meta.json",
            &[],
            LogFile::SubagentMeta {
                session_id: "s1".to_string(),
                agent: "agent-a1".to_string(),
                hidden: false,
            },
        ),
        ("p1/s1.json", &[], LogFile::NotALog),
        ("s1.jsonl", &[], LogFile::NotALog),
        ("p1/x/s1.jsonl", &[], LogFile::NotALog),
        ("p1/s1/other/a.jsonl", &[], LogFile::NotALog),
        ("p1/s1.JSONL", &[], LogFile::NotALog),
        ("p1/s1/subagents/.meta.json", &[], LogFile::NotALog),
        ("p1/s1/agent-a1.meta.json", &[], LogFile::NotALog),
        ("p1/s1/subagents/notes.txt", &[], LogFile::NotALog),
    ];
    for (relative, filters, expected) in rows {
        assert_eq!(
            classify(&root.path, relative, filters),
            expected,
            "{relative}"
        );
    }
}

#[test]
fn path_outside_root_is_not_a_log() {
    let root = TempRoot::new("classify-outside");
    let outside = std::env::temp_dir().join("magic-island-store-somewhere-else/p1/s1.jsonl");
    assert_eq!(classify_path(&root.path, &outside, &[]), LogFile::NotALog);
}
