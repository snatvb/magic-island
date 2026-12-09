use super::*;
use std::fs;
use std::time::Duration;

use chrono::{DateTime, Utc};

use crate::store::response_key;
use magic_island_core::agent::{HistoryCover, HistoryRequest};
use magic_island_core::pricing::PriceTable;
use std::collections::HashSet;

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

fn request() -> HistoryRequest {
    HistoryRequest {
        since: since(),
        cover: None,
    }
}

fn visited(root: &TempRoot) -> (Result<bool, AgentError>, Vec<String>) {
    let spec = ClaudeSpec::new(root.path.clone(), Vec::new());
    let mut ids = Vec::new();
    let result = spec.history(request()).and_then(|mut history| {
        history
            .walk
            .visit_all(&mut |session| ids.push(session.id().to_string()))?;
        Ok(history.absent)
    });
    (result, ids)
}

#[test]
fn a_missing_root_is_absent_and_visits_nothing() {
    let root = TempRoot::missing("missing-root");
    let (result, ids) = visited(&root);
    assert_eq!(result, Ok(true));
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
    assert_eq!(result, Ok(false));
    assert_eq!(ids, vec!["s1"]);
}

#[test]
fn a_main_log_and_a_subagent_log_visit_the_session_once_per_stream() {
    let root = TempRoot::new("main-and-subagent");
    root.write("p1/s1.jsonl", None);
    root.write("p1/s1/subagents/a.jsonl", None);
    let (result, ids) = visited(&root);
    assert_eq!(result, Ok(false));
    assert_eq!(ids, vec!["s1", "s1"]);
}

#[test]
fn a_log_older_than_the_window_is_not_visited() {
    let root = TempRoot::new("old-log");
    let before = SystemTime::from(since()) - Duration::from_secs(86_400);
    root.write("p1/s1.jsonl", Some(before));
    let (result, ids) = visited(&root);
    assert_eq!(result, Ok(false));
    assert!(ids.is_empty());
}

fn walk_all(root: &TempRoot) -> (Vec<DateTime<Utc>>, Vec<String>) {
    let spec = ClaudeSpec::new(root.path.clone(), Vec::new());
    let mut history = spec.history(request()).unwrap();
    let mut times = Vec::new();
    let mut ids = Vec::new();
    while let Some(modified) = history.walk.next_modified() {
        times.push(modified);
        history
            .walk
            .step(&mut |session| ids.push(session.id().to_string()))
            .unwrap();
    }
    (times, ids)
}

fn at_hours(hours: u64) -> SystemTime {
    SystemTime::from(since()) + Duration::from_secs(3600 * hours)
}

#[test]
fn units_are_visited_newest_first_and_equal_times_go_by_path() {
    let root = TempRoot::new("newest-first");
    root.write("p2/s2.jsonl", Some(at_hours(1)));
    root.write("p3/s3.jsonl", Some(at_hours(2)));
    root.write("p9/s4.jsonl", Some(at_hours(3)));
    root.write("p0/s5.jsonl", Some(at_hours(3)));
    root.write("p1/s1.jsonl", Some(at_hours(4)));
    let (times, ids) = walk_all(&root);
    assert_eq!(ids, ["s1", "s5", "s4", "s3", "s2"]);
    assert!(times.windows(2).all(|pair| pair[0] >= pair[1]));
}

#[cfg(unix)]
#[test]
fn an_unreadable_unit_stays_in_place_and_the_next_step_retries_it() {
    use std::os::unix::fs::PermissionsExt;

    let root = TempRoot::new("unreadable-unit");
    root.write("p1/s1.jsonl", None);
    let file = root.path.join("p1/s1.jsonl");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
    let spec = ClaudeSpec::new(root.path.clone(), Vec::new());
    let mut history = spec.history(request()).unwrap();
    let pending = history.walk.next_modified();
    let mut ids = Vec::new();
    let error = history
        .walk
        .step(&mut |session| ids.push(session.id().to_string()))
        .unwrap_err();
    assert!(error.to_string().starts_with(&file.display().to_string()));
    assert_eq!(history.walk.next_modified(), pending);
    assert!(ids.is_empty());
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
    history
        .walk
        .step(&mut |session| ids.push(session.id().to_string()))
        .unwrap();
    assert_eq!(ids, ["s1"]);
    assert_eq!(history.walk.next_modified(), None);
}

#[test]
fn a_response_copied_into_an_older_and_a_newer_file_is_counted_in_the_newer_one() {
    let root = TempRoot::new("copy-newest-owner");
    root.write("p1/s1.jsonl", Some(at_hours(1)));
    root.write("p2/s2.jsonl", Some(at_hours(2)));
    let spec = ClaudeSpec::new(root.path.clone(), Vec::new());
    let prices = PriceTable::embedded();
    let mut costs: Vec<(String, f64)> = Vec::new();
    let mut history = spec.history(request()).unwrap();
    history
        .walk
        .visit_all(&mut |session| {
            costs.push((session.id().to_string(), session.cost_total(&prices)));
        })
        .unwrap();
    assert_eq!(costs.len(), 2);
    assert_eq!(costs[0].0, "s2");
    assert!(costs[0].1 > 0.0);
    assert_eq!(costs[1].0, "s1");
    assert_eq!(costs[1].1, 0.0);
}

#[test]
fn a_file_deleted_after_the_listing_is_skipped_and_the_rest_is_visited() {
    let root = TempRoot::new("deleted-after-listing");
    root.write("p1/s1.jsonl", Some(at_hours(2)));
    root.write("p2/s2.jsonl", Some(at_hours(1)));
    let spec = ClaudeSpec::new(root.path.clone(), Vec::new());
    let mut history = spec.history(request()).unwrap();
    fs::remove_file(root.path.join("p1/s1.jsonl")).unwrap();
    let mut ids = Vec::new();
    history
        .walk
        .visit_all(&mut |session| ids.push(session.id().to_string()))
        .unwrap();
    assert_eq!(ids, ["s2"]);
}

fn at_hour(hour: i64) -> SystemTime {
    SystemTime::from(since() + chrono::TimeDelta::hours(hour))
}

fn covered(held: &[PathBuf], claimed: HashSet<u64>) -> HistoryRequest {
    HistoryRequest {
        since: since(),
        cover: Some(HistoryCover {
            held: held.iter().cloned().collect(),
            claimed,
        }),
    }
}

#[test]
fn a_held_file_is_not_read_and_does_not_set_its_unit_time() {
    let root = TempRoot::missing("cover-held-unit");
    root.write("p/s.jsonl", Some(at_hour(3)));
    root.write("p/s/subagents/a.jsonl", Some(at_hour(1)));
    root.write("p/k.jsonl", Some(at_hour(2)));
    let held = [root.path.join("p/s.jsonl")];
    let spec = ClaudeSpec::new(root.path.clone(), Vec::new());
    let mut history = spec
        .history(covered(&held, HashSet::new()))
        .expect("the history opens");
    assert_eq!(
        history.walk.next_modified(),
        Some(DateTime::<Utc>::from(at_hour(2)))
    );
    let mut ids = Vec::new();
    history
        .walk
        .visit_all(&mut |session| ids.push(session.id().to_string()))
        .expect("the walk runs");
    assert_eq!(ids, vec!["k", "s"]);
}

#[test]
fn a_response_the_memory_claimed_is_not_counted_in_an_unheld_file() {
    let root = TempRoot::new("cover-claimed");
    root.write("p/old.jsonl", None);
    let claimed = HashSet::from([response_key("msg_1", Some("req_1"))]);
    let spec = ClaudeSpec::new(root.path.clone(), Vec::new());
    let mut history = spec
        .history(covered(&[], claimed))
        .expect("the history opens");
    let mut counted = Vec::new();
    history
        .walk
        .visit_all(&mut |session| counted.push(session.message_count()))
        .expect("the walk runs");
    assert_eq!(counted, vec![0]);
}
