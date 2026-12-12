use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};

use super::*;
use magic_island_domain::agent::{Agent, ChangeKind, ReadWindow};

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> TempDir {
        let path = std::env::temp_dir().join(format!(
            "magic-island-claude-agent-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        TempDir(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn epoch() -> DateTime<Utc> {
    DateTime::<Utc>::from_timestamp(0, 0).unwrap()
}

fn whole_history() -> ReadWindow {
    ReadWindow {
        since: epoch(),
        keep_from: epoch(),
    }
}

fn agent_for(root: &Path) -> ClaudeAgent {
    ClaudeAgent::new(root.to_path_buf(), Vec::new())
}

#[test]
fn the_log_filter_keeps_only_the_kinds_and_paths_that_change_sessions() {
    let rows: [(ChangeKind, &str, bool); 13] = [
        (ChangeKind::Modify, "a.jsonl", true),
        (ChangeKind::Modify, "b.txt", false),
        (
            ChangeKind::Modify,
            "p/s1/subagents/agent-a1.meta.json",
            true,
        ),
        (ChangeKind::Modify, "notes.txt", false),
        (ChangeKind::Create, "a.jsonl", true),
        (ChangeKind::Modify, "a.jsonl", true),
        (ChangeKind::Other, "a.jsonl", false),
        (ChangeKind::Other, "a.jsonl", false),
        (ChangeKind::Any, "a.jsonl", false),
        (ChangeKind::Other, "a.jsonl", false),
        (ChangeKind::Modify, "b.jsonl", true),
        (ChangeKind::Modify, "a.jsonl", true),
        (ChangeKind::Create, "b.txt", false),
    ];
    let filter = agent_for(Path::new("R")).watch().filter;
    for (kind, path, expected) in rows {
        assert_eq!(filter(kind, Path::new(path)), expected, "{kind:?} {path}");
    }
}

#[test]
fn a_missing_logs_folder_reads_no_files() {
    let dir = TempDir::new("missing");
    let mut agent = agent_for(&dir.0.join("absent"));
    let report = agent
        .read_window(whole_history())
        .expect("a missing folder is not an error");
    assert_eq!(report.files, 0);
    assert_eq!(report.sessions, None);
}

#[test]
fn a_logs_path_that_is_a_file_fails_with_the_folder_named() {
    let dir = TempDir::new("file-root");
    let root = dir.0.join("logs");
    fs::write(&root, "").unwrap();
    let mut agent = agent_for(&root);
    let error = agent
        .read_window(whole_history())
        .expect_err("a file is not a logs folder");
    assert!(
        error.to_string().starts_with("logs folder not readable: "),
        "{error}"
    );
}

#[cfg(unix)]
#[test]
fn an_unreadable_log_is_retried_until_it_reads() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new("unreadable");
    let log = dir.0.join("p").join("s1.jsonl");
    fs::create_dir_all(log.parent().unwrap()).unwrap();
    fs::write(&log, "").unwrap();
    fs::set_permissions(&log, fs::Permissions::from_mode(0o000)).unwrap();
    let mut agent = agent_for(&dir.0);
    agent
        .read_window(whole_history())
        .expect("the folder reads");
    let locked = !agent.complete();
    fs::set_permissions(&log, fs::Permissions::from_mode(0o644)).unwrap();
    agent.retry_failed();
    assert!(locked, "the unreadable log must be a failed read");
    assert!(agent.complete(), "the log reads after the retry");
}

#[test]
fn present_follows_the_logs_folder() {
    let dir = TempDir::new("present");
    assert!(agent_for(&dir.0).present());
    assert!(!agent_for(&dir.0.join("absent")).present());
}

#[test]
fn absent_follows_the_logs_folder() {
    let dir = TempDir::new("absent");
    assert!(!agent_for(&dir.0).absent());
    assert!(agent_for(&dir.0.join("absent")).absent());
}

const ANSWER: &str = r#"{"type":"assistant","timestamp":"2026-11-30T10:00:07.000Z","requestId":"req_{}","message":{"id":"msg_{}","model":"claude-opus-5-5","stop_reason":"end_turn","usage":{"input_tokens":2,"output_tokens":3}}}"#;

fn session_log(name: &str, answers: u32) -> (TempDir, PathBuf) {
    let dir = TempDir::new(name);
    let path = dir.0.join("p1").join("s1.jsonl");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let body: String = (1..=answers)
        .map(|n| ANSWER.replace("{}", &n.to_string()) + "\n")
        .collect();
    fs::write(&path, body).unwrap();
    (dir, path)
}

#[test]
fn a_cold_scan_leaves_no_spare_answer_slots() {
    let (dir, _) = session_log("shrink", 5);
    let mut agent = agent_for(&dir.0);
    agent.read_window(whole_history()).expect("the scan reads");
    let sessions: Vec<&Session> = agent.sessions().collect();
    assert_eq!(sessions.len(), 1);
    for session in sessions {
        assert_eq!(session.message_count(), 5);
        assert_eq!(session.spare_answer_slots(), 0);
    }
}

#[test]
fn answers_appended_after_the_cold_scan_still_ingest_and_merge() {
    use std::io::Write;
    let (dir, path) = session_log("shrink-append", 5);
    let mut agent = agent_for(&dir.0);
    agent.read_window(whole_history()).expect("the scan reads");
    {
        let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
        writeln!(file, "{}", ANSWER.replace("{}", "5")).unwrap();
        writeln!(file, "{}", ANSWER.replace("{}", "6")).unwrap();
    }
    agent.read_changes(vec![path], whole_history());
    let session = agent.sessions().next().expect("the session is tracked");
    assert_eq!(session.message_count(), 6);
}
