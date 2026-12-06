use super::*;
use std::fs;
use std::time::Duration;

const ASSISTANT: &str = r#"{"type":"assistant","timestamp":"2026-11-30T10:00:00.000Z","requestId":"req_1","message":{"id":"msg_1","model":"claude-opus-5-5","stop_reason":"end_turn","usage":{"input_tokens":10,"output_tokens":20}}}"#;

struct TempRoot {
    path: PathBuf,
}

impl TempRoot {
    fn new(name: &str) -> TempRoot {
        let root = TempRoot::missing(name);
        fs::create_dir_all(&root.path).unwrap();
        root
    }

    fn missing(name: &str) -> TempRoot {
        let path = std::env::temp_dir().join(format!(
            "magic-island-claude-spec-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        TempRoot { path }
    }

    fn file(name: &str) -> TempRoot {
        let root = TempRoot::missing(name);
        fs::write(&root.path, "not a folder").unwrap();
        root
    }

    fn write(&self, relative: &str, modified: Option<SystemTime>) {
        let path = self.path.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, format!("{ASSISTANT}\n")).unwrap();
        if let Some(modified) = modified {
            let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
            file.set_modified(modified).unwrap();
        }
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
        let _ = fs::remove_file(&self.path);
    }
}

fn since() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-11-29T00:00:00Z")
        .expect("valid timestamp")
        .with_timezone(&Utc)
}

fn visited(root: &TempRoot) -> (Result<History, AgentError>, Vec<String>) {
    let spec = ClaudeSpec::new(root.path.clone(), Vec::new());
    let mut ids = Vec::new();
    let result = spec.history(since(), &mut |session| ids.push(session.id().to_string()));
    (result, ids)
}

#[test]
fn a_missing_root_is_absent_and_visits_nothing() {
    let root = TempRoot::missing("missing-root");
    let (result, ids) = visited(&root);
    assert_eq!(result, Ok(History { absent: true }));
    assert!(ids.is_empty());
}

#[test]
fn a_root_that_is_a_file_is_an_error() {
    let root = TempRoot::file("root-is-file");
    let (result, ids) = visited(&root);
    assert!(result.is_err());
    assert!(ids.is_empty());
}

#[test]
fn a_main_log_inside_the_window_is_visited_once() {
    let root = TempRoot::new("one-main-log");
    root.write("p1/s1.jsonl", None);
    let (result, ids) = visited(&root);
    assert_eq!(result, Ok(History { absent: false }));
    assert_eq!(ids, vec!["s1"]);
}

#[test]
fn a_main_log_and_a_subagent_log_visit_the_session_once_per_stream() {
    let root = TempRoot::new("main-and-subagent");
    root.write("p1/s1.jsonl", None);
    root.write("p1/s1/subagents/a.jsonl", None);
    let (result, ids) = visited(&root);
    assert_eq!(result, Ok(History { absent: false }));
    assert_eq!(ids, vec!["s1", "s1"]);
}

#[test]
fn a_log_older_than_the_window_is_not_visited() {
    let root = TempRoot::new("old-log");
    let before = SystemTime::from(since()) - Duration::from_secs(86_400);
    root.write("p1/s1.jsonl", Some(before));
    let (result, ids) = visited(&root);
    assert_eq!(result, Ok(History { absent: false }));
    assert!(ids.is_empty());
}
