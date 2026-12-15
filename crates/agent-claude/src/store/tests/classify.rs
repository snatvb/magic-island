use super::*;

#[test]
fn main_log_classifies_as_main() {
    let root = TempRoot::new("classify-main");
    assert_eq!(
        classify(&root.path, "p1/s1.jsonl", &[]),
        LogFile::Session {
            session_id: "s1".to_string(),
            stream: Lane::Main,
            hidden: false,
        }
    );
}

#[test]
fn subagent_log_classifies_as_subagent() {
    let root = TempRoot::new("classify-sub");
    assert_eq!(
        classify(&root.path, "p1/s1/subagents/a1.jsonl", &[]),
        LogFile::Session {
            session_id: "s1".to_string(),
            stream: Lane::Subagent("a1".to_string()),
            hidden: false,
        }
    );
}

#[test]
fn other_shapes_are_not_logs() {
    let root = TempRoot::new("classify-shapes");
    for relative in [
        "p1/s1.json",
        "s1.jsonl",
        "p1/x/s1.jsonl",
        "p1/s1/other/a.jsonl",
    ] {
        assert_eq!(
            classify(&root.path, relative, &[]),
            LogFile::NotALog,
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

#[test]
fn uppercase_extension_is_not_a_log() {
    let root = TempRoot::new("classify-upper");
    assert_eq!(classify(&root.path, "p1/s1.JSONL", &[]), LogFile::NotALog);
}

#[test]
fn filtered_slug_classifies_as_a_hidden_main_session() {
    let root = TempRoot::new("classify-filtered");
    let slug = "C--Users-x-AppData-Local-Temp-t3code-claude-title-abc";
    assert_eq!(
        classify(&root.path, &format!("{slug}/s1.jsonl"), &[TITLE_FILTER]),
        LogFile::Session {
            session_id: "s1".to_string(),
            stream: Lane::Main,
            hidden: true,
        }
    );
}

#[test]
fn filter_is_case_sensitive() {
    let root = TempRoot::new("classify-case");
    assert_eq!(
        classify(
            &root.path,
            "x-T3CODE-CLAUDE-TITLE-y/s1.jsonl",
            &[TITLE_FILTER]
        ),
        LogFile::Session {
            session_id: "s1".to_string(),
            stream: Lane::Main,
            hidden: false,
        }
    );
}

#[test]
fn subagent_meta_file_classifies_as_meta() {
    let root = TempRoot::new("classify-meta");
    assert_eq!(
        classify(&root.path, "p1/s1/subagents/agent-a1.meta.json", &[]),
        LogFile::SubagentMeta {
            session_id: "s1".to_string(),
            agent: "agent-a1".to_string(),
            hidden: false,
        }
    );
    for relative in [
        "p1/s1/subagents/.meta.json",
        "p1/s1/agent-a1.meta.json",
        "p1/s1/subagents/notes.txt",
    ] {
        assert_eq!(
            classify(&root.path, relative, &[]),
            LogFile::NotALog,
            "{relative}"
        );
    }
}

#[test]
fn empty_filter_matches_nothing() {
    let root = TempRoot::new("classify-empty-filter");
    assert_eq!(
        classify(&root.path, "p1/s1.jsonl", &[""]),
        LogFile::Session {
            session_id: "s1".to_string(),
            stream: Lane::Main,
            hidden: false,
        }
    );
}
