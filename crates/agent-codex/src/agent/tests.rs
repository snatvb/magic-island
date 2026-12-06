use super::*;
use std::fs;

use chrono::Duration;

use crate::names::tests::index_line;
use crate::store::tests::{
    CHILD, PARENT, TempRoot, joined, main_meta, rollout_name, turn_context, usage,
};

const OLD: &str = "11111111-2222-3333-4444-555555555555";

fn window(since: DateTime<Utc>) -> ReadWindow {
    ReadWindow {
        since,
        keep_from: since,
    }
}

fn set_modified(path: &Path, at: DateTime<Utc>) {
    fs::OpenOptions::new()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(SystemTime::from(at))
        .unwrap();
}

#[test]
fn present_and_absent_follow_the_sessions_folder() {
    let root = TempRoot::new("agent-present");
    let agent = CodexAgent::new(root.path.clone());
    assert!(!agent.present());
    assert!(agent.absent());
    fs::create_dir_all(root.path.join("sessions")).unwrap();
    assert!(agent.present());
    assert!(!agent.absent());
}

#[test]
fn read_window_reads_sessions_and_archive_inside_the_window() {
    let root = TempRoot::new("agent-window");
    let now = Utc::now();
    root.write(
        &format!("sessions/{}", rollout_name(PARENT)),
        &joined(&[main_meta(PARENT), turn_context(), usage(3, "resp_1")]),
    );
    root.write(
        &format!("archived_sessions/{}", rollout_name(CHILD)),
        &joined(&[main_meta(CHILD), turn_context(), usage(3, "resp_2")]),
    );
    let old = root.write(
        &format!("sessions/{}", rollout_name(OLD)),
        &joined(&[main_meta(OLD), turn_context(), usage(3, "resp_old")]),
    );
    set_modified(&old, now - Duration::hours(2));
    let mut agent = CodexAgent::new(root.path.clone());
    let report = agent.read_window(window(now - Duration::hours(1))).unwrap();
    assert_eq!(report.files, 2);
    let mut ids: Vec<&str> = agent.sessions().map(|session| session.id()).collect();
    ids.sort();
    assert_eq!(ids, vec![PARENT, CHILD]);
}

#[test]
fn read_changes_picks_up_an_appended_line() {
    let root = TempRoot::new("agent-changes");
    let now = Utc::now();
    let relative = format!("sessions/{}", rollout_name(PARENT));
    let path = root.write(
        &relative,
        &joined(&[main_meta(PARENT), turn_context(), usage(3, "resp_1")]),
    );
    let mut agent = CodexAgent::new(root.path.clone());
    agent.read_window(window(now - Duration::hours(1))).unwrap();
    root.append(&relative, &format!("{}\n", usage(6, "resp_2")));
    assert_eq!(agent.read_changes(vec![path], window(now)), 1);
    let session = agent
        .sessions()
        .find(|session| session.id() == PARENT)
        .expect("session present");
    assert_eq!(session.message_count(), 2);
}

fn name_of(agent: &CodexAgent) -> String {
    agent
        .sessions()
        .find(|session| session.id() == PARENT)
        .expect("session present")
        .name()
}

#[test]
fn a_named_thread_shows_its_name() {
    let root = TempRoot::new("agent-names");
    let now = Utc::now();
    let relative = format!("sessions/{}", rollout_name(PARENT));
    let path = root.write(
        &relative,
        &joined(&[main_meta(PARENT), turn_context(), usage(3, "resp_1")]),
    );
    root.write(
        "session_index.jsonl",
        &format!("{}\n", index_line(PARENT, "First name")),
    );
    let mut agent = CodexAgent::new(root.path.clone());
    agent.read_window(window(now - Duration::hours(1))).unwrap();
    assert_eq!(name_of(&agent), "First name");
    root.append(
        "session_index.jsonl",
        &format!("{}\n", index_line(PARENT, "Renamed")),
    );
    root.append(&relative, &format!("{}\n", usage(6, "resp_2")));
    agent.read_changes(vec![path], window(now));
    assert_eq!(name_of(&agent), "Renamed");
}

#[cfg(unix)]
#[test]
fn an_unreadable_rollout_is_retried_until_it_reads() {
    use std::os::unix::fs::PermissionsExt;
    let root = TempRoot::new("agent-unreadable");
    let path = root.write(
        &format!("sessions/{}", rollout_name(PARENT)),
        &joined(&[main_meta(PARENT), turn_context(), usage(3, "resp_1")]),
    );
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
    let mut agent = CodexAgent::new(root.path.clone());
    agent
        .read_window(window(Utc::now() - Duration::hours(1)))
        .unwrap();
    let locked = !agent.complete();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    agent.retry_failed();
    assert!(locked, "the unreadable rollout must be a failed read");
    assert!(agent.complete(), "the rollout reads after the retry");
    assert_eq!(agent.sessions().count(), 1);
}

#[test]
fn a_rollout_gone_before_its_read_is_not_a_failed_read() {
    let root = TempRoot::new("agent-gone");
    let mut agent = CodexAgent::new(root.path.clone());
    let gone = root.path.join("sessions").join(rollout_name(PARENT));
    assert_eq!(agent.read_changes(vec![gone], window(Utc::now())), 1);
    assert!(agent.complete());
}
