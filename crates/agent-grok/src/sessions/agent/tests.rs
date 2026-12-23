use super::*;
use std::fs;

use chrono::TimeDelta;

use crate::sessions::fixture::{META, OTHER_SESSION, SESSION, TempHome, USAGE, at, set_modified};
use crate::sessions::folder::{META_FILE, MODEL_FILE, STARTED_FILE, USAGE_FILE, WAL_FILE};

fn window(since: DateTime<Utc>) -> ReadWindow {
    ReadWindow {
        since,
        keep_from: since,
    }
}

fn from_the_start() -> ReadWindow {
    window(DateTime::from_timestamp(0, 0).unwrap())
}

fn running(agent: &GrokAgent, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    agent
        .sessions()
        .find(|session| session.id() == SESSION)
        .and_then(|session| session.turn().running_since(now))
}

fn message_count(agent: &GrokAgent, id: &str) -> Option<usize> {
    agent
        .sessions()
        .find(|session| session.id() == id)
        .map(|session| session.message_count())
}

fn active_list(id: &str) -> String {
    format!(r#"[{{"session_id":"{id}"}}]"#)
}

#[test]
fn present_and_absent_follow_the_sessions_folder() {
    let home = TempHome::new("grok-agent-present");
    let agent = GrokAgent::new(home.path.clone());
    assert!(!agent.present());
    assert!(agent.absent());
    fs::create_dir_all(home.sessions()).unwrap();
    assert!(agent.present());
    assert!(!agent.absent());
}

#[test]
fn a_turn_starts_when_its_started_file_appears_and_ends_when_it_is_removed() {
    let home = TempHome::new("grok-agent-turn");
    home.session(SESSION);
    home.write_active(&active_list(SESSION));
    let mut agent = GrokAgent::new(home.path.clone());
    agent.read_window(from_the_start()).unwrap();
    assert_eq!(running(&agent, at(1)), None);

    let started = home.session_file(SESSION, STARTED_FILE, "");
    set_modified(&started, at(0));
    assert_eq!(
        agent.read_changes(vec![started.clone()], from_the_start()),
        1
    );
    assert_eq!(running(&agent, at(1)), Some(at(0)));

    fs::remove_file(&started).unwrap();
    assert_eq!(agent.read_changes(vec![started], from_the_start()), 1);
    assert_eq!(running(&agent, at(1)), None);
}

#[test]
fn a_finished_turn_keeps_its_end_as_last_activity_when_the_turn_ends() {
    let home = TempHome::new("grok-agent-finish");
    home.session(SESSION);
    home.write_active(&active_list(SESSION));
    let started = home.session_file(SESSION, STARTED_FILE, "");
    set_modified(&started, at(0));
    let usage = home.session_file(SESSION, USAGE_FILE, USAGE);
    let mut agent = GrokAgent::new(home.path.clone());
    agent.read_window(from_the_start()).unwrap();
    agent.read_changes(vec![usage], from_the_start());
    fs::remove_file(&started).unwrap();
    agent.read_changes(vec![started], from_the_start());
    let session = agent
        .sessions()
        .find(|session| session.id() == SESSION)
        .unwrap();
    let ended = at(3) + TimeDelta::seconds(58) + TimeDelta::microseconds(38_268);
    assert_eq!(session.turn().running_since(at(4)), None);
    assert_eq!(session.turn().last_activity(), Some(ended));
}

#[test]
fn a_half_written_usage_keeps_the_last_session_until_it_reads_again() {
    let home = TempHome::new("grok-agent-half");
    home.session(SESSION);
    let usage = home.session_file(SESSION, USAGE_FILE, USAGE);
    let mut agent = GrokAgent::new(home.path.clone());
    agent.read_window(from_the_start()).unwrap();
    assert_eq!(message_count(&agent, SESSION), Some(2));

    fs::write(&usage, r#"{"turns":["#).unwrap();
    agent.read_changes(vec![usage.clone()], from_the_start());
    assert_eq!(message_count(&agent, SESSION), Some(2));
    assert!(!agent.complete());

    fs::write(&usage, r#"{"turns":[]}"#).unwrap();
    agent.retry_failed();
    assert!(agent.complete());
    assert_eq!(message_count(&agent, SESSION), Some(0));
}

#[test]
fn a_removed_folder_drops_its_session() {
    let home = TempHome::new("grok-agent-removed");
    home.session(SESSION);
    home.session_file(SESSION, USAGE_FILE, USAGE);
    let mut agent = GrokAgent::new(home.path.clone());
    agent.read_window(from_the_start()).unwrap();
    assert_eq!(agent.sessions().count(), 1);

    fs::remove_dir_all(home.folder(SESSION)).unwrap();
    agent.read_changes(vec![home.folder(SESSION)], from_the_start());
    assert_eq!(agent.sessions().count(), 0);
}

#[test]
fn read_window_takes_only_folders_changed_since_the_window() {
    let home = TempHome::new("grok-agent-window");
    let fresh = home.session_file(SESSION, META_FILE, META);
    set_modified(&fresh, at(0));
    let old = home.session_file(OTHER_SESSION, META_FILE, META);
    set_modified(&old, at(-600));
    let mut agent = GrokAgent::new(home.path.clone());
    let report = agent.read_window(window(at(-60))).unwrap();
    assert_eq!(report.files, 1);
    let ids: Vec<&str> = agent.sessions().map(|session| session.id()).collect();
    assert_eq!(ids, vec![SESSION]);
}

#[test]
fn a_folder_with_only_a_model_file_is_not_loaded() {
    let home = TempHome::new("grok-agent-model-only");
    home.session_file(OTHER_SESSION, MODEL_FILE, "grok-4.7");
    let mut agent = GrokAgent::new(home.path.clone());
    agent.read_window(from_the_start()).unwrap();
    assert_eq!(agent.sessions().count(), 0);
}

#[test]
fn the_watch_passes_the_turn_files_and_the_end_of_a_turn() {
    let home = TempHome::new("grok-agent-watch");
    let agent = GrokAgent::new(home.path.clone());
    let filter = agent.watch().filter;
    let folder = home.folder(SESSION);
    assert!((*filter)(ChangeKind::Other, &folder.join(STARTED_FILE)));
    assert!((*filter)(ChangeKind::Create, &folder.join(STARTED_FILE)));
    assert!(!(*filter)(ChangeKind::Other, &folder.join(USAGE_FILE)));
    assert!((*filter)(ChangeKind::Modify, &folder.join(USAGE_FILE)));
    assert!(!(*filter)(ChangeKind::Create, &folder.join(MODEL_FILE)));
}

#[test]
fn a_running_turn_is_read_again_without_a_file_event() {
    let home = TempHome::new("grok-agent-quiet");
    home.session(SESSION);
    home.write_active(&active_list(SESSION));
    set_modified(&home.session_file(SESSION, STARTED_FILE, ""), at(0));
    let wal = home.session_file(SESSION, WAL_FILE, "");
    set_modified(&wal, at(0));
    let mut agent = GrokAgent::new(home.path.clone());
    agent.read_window(from_the_start()).unwrap();
    assert_eq!(running(&agent, at(12)), None);

    set_modified(&wal, at(11));
    agent.read_changes(Vec::new(), from_the_start());
    assert_eq!(running(&agent, at(12)), Some(at(0)));

    home.write_active("[]");
    agent.read_changes(Vec::new(), from_the_start());
    assert_eq!(running(&agent, at(12)), None);
}
