use super::*;
use std::fs;
use std::path::PathBuf;

use chrono::{Duration, Utc};
use magic_island_domain::agent::HistoryRequest;
use magic_island_domain::session::Session;

use crate::names::tests::index_line;
use crate::store::tests::{
    CHILD, GRANDCHILD, PARENT, TempRoot, child_meta, joined, main_meta, rollout_name, turn_context,
    usage,
};

const BROKEN: &str = "0195a1b2-0000-7000-8000-000000000bad";

fn request() -> HistoryRequest {
    HistoryRequest {
        since: Utc::now() - Duration::hours(1),
        cover: None,
    }
}

fn visited_sessions(spec: &CodexSpec) -> (History, Vec<(String, usize)>) {
    let mut seen: Vec<(String, usize)> = Vec::new();
    let mut history = spec.history(request()).unwrap();
    history
        .walk
        .visit_all(&mut |session: &Session| {
            seen.push((session.id().to_string(), session.message_count()));
        })
        .unwrap();
    (history, seen)
}

#[test]
fn history_without_a_sessions_folder_is_absent() {
    let root = TempRoot::new("spec-absent");
    let spec = CodexSpec::new(root.path.clone());
    let (history, seen) = visited_sessions(&spec);
    assert!(history.absent);
    assert!(seen.is_empty());
}

#[test]
fn history_visits_one_session_per_owner_with_the_subagent_inside() {
    let root = TempRoot::new("spec-owners");
    root.write(
        &format!("sessions/{}", rollout_name(PARENT)),
        &joined(&[main_meta(PARENT), turn_context(), usage(3, "resp_p")]),
    );
    root.write(
        &format!("sessions/{}", rollout_name(CHILD)),
        &joined(&[
            child_meta(CHILD, PARENT, "Ada"),
            turn_context(),
            usage(6, "resp_c"),
        ]),
    );
    let spec = CodexSpec::new(root.path.clone());
    let (history, seen) = visited_sessions(&spec);
    assert!(!history.absent);
    assert_eq!(seen, vec![(PARENT.to_string(), 2)]);
}

fn write_aged(root: &TempRoot, id: &str, lines: &[String], age_minutes: i64) {
    let path = root.write(&format!("sessions/{}", rollout_name(id)), &joined(lines));
    fs::OpenOptions::new()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified((Utc::now() - Duration::minutes(age_minutes)).into())
        .unwrap();
}

#[test]
fn history_visits_a_nested_subagent_inside_the_root_session() {
    let root = TempRoot::new("spec-nested");
    write_aged(
        &root,
        PARENT,
        &[main_meta(PARENT), turn_context(), usage(3, "resp_p")],
        20,
    );
    write_aged(
        &root,
        CHILD,
        &[
            child_meta(CHILD, PARENT, "Ada"),
            turn_context(),
            usage(4, "resp_c"),
        ],
        10,
    );
    write_aged(
        &root,
        GRANDCHILD,
        &[
            child_meta(GRANDCHILD, CHILD, "Bob"),
            turn_context(),
            usage(5, "resp_g"),
        ],
        30,
    );
    let spec = CodexSpec::new(root.path.clone());
    let (_, seen) = visited_sessions(&spec);
    assert_eq!(seen, vec![(PARENT.to_string(), 3)]);
}

#[test]
fn history_visits_archived_sessions() {
    let root = TempRoot::new("spec-archived");
    fs::create_dir_all(root.path.join("sessions")).unwrap();
    root.write(
        &format!("archived_sessions/{}", rollout_name(CHILD)),
        &joined(&[main_meta(CHILD), turn_context(), usage(3, "resp_a")]),
    );
    let spec = CodexSpec::new(root.path.clone());
    let (history, seen) = visited_sessions(&spec);
    assert!(!history.absent);
    assert_eq!(seen, vec![(CHILD.to_string(), 1)]);
}

#[test]
fn history_names_sessions_from_the_index() {
    let root = TempRoot::new("spec-names");
    root.write(
        &format!("sessions/{}", rollout_name(PARENT)),
        &joined(&[main_meta(PARENT), turn_context(), usage(3, "resp_p")]),
    );
    root.write(
        "session_index.jsonl",
        &format!("{}\n", index_line(PARENT, "Fix login")),
    );
    let spec = CodexSpec::new(root.path.clone());
    let mut names: Vec<String> = Vec::new();
    spec.history(request())
        .unwrap()
        .walk
        .visit_all(&mut |session: &Session| names.push(session.name()))
        .unwrap();
    assert_eq!(names, vec!["Fix login".to_string()]);
}

#[test]
fn owner_groups_are_visited_newest_first_by_their_latest_file() {
    let root = TempRoot::new("spec-newest-group");
    write_aged(
        &root,
        GRANDCHILD,
        &[main_meta(GRANDCHILD), turn_context(), usage(2, "resp_g")],
        40,
    );
    write_aged(
        &root,
        PARENT,
        &[main_meta(PARENT), turn_context(), usage(3, "resp_p")],
        30,
    );
    write_aged(
        &root,
        CHILD,
        &[
            child_meta(CHILD, PARENT, "Ada"),
            turn_context(),
            usage(4, "resp_c"),
        ],
        5,
    );
    let spec = CodexSpec::new(root.path.clone());
    let (_, seen) = visited_sessions(&spec);
    let ids: Vec<&str> = seen.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(ids, [PARENT, GRANDCHILD]);
}

#[cfg(unix)]
#[test]
fn a_file_with_an_unreadable_header_is_its_own_unit_whose_step_always_fails() {
    use std::os::unix::fs::PermissionsExt;

    let root = TempRoot::new("spec-unreadable-header");
    write_aged(
        &root,
        PARENT,
        &[main_meta(PARENT), turn_context(), usage(3, "resp_p")],
        10,
    );
    write_aged(
        &root,
        CHILD,
        &[main_meta(CHILD), turn_context(), usage(4, "resp_c")],
        20,
    );
    write_aged(
        &root,
        BROKEN,
        &[main_meta(BROKEN), turn_context(), usage(9, "resp_b")],
        30,
    );
    let broken: PathBuf = root.path.join(format!("sessions/{}", rollout_name(BROKEN)));
    fs::set_permissions(&broken, fs::Permissions::from_mode(0o000)).unwrap();
    let spec = CodexSpec::new(root.path.clone());
    let mut history = spec.history(request()).unwrap();
    let mut seen: Vec<String> = Vec::new();
    let mut visit = |session: &Session| seen.push(session.id().to_string());
    history.walk.step(&mut visit).unwrap();
    history.walk.step(&mut visit).unwrap();
    let pending = history.walk.next_modified();
    let error = history.walk.step(&mut visit).unwrap_err();
    assert!(error.to_string().starts_with(&broken.display().to_string()));
    assert_eq!(history.walk.next_modified(), pending);
    fs::set_permissions(&broken, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(history.walk.step(&mut visit).is_err());
    assert_eq!(seen, [PARENT, CHILD]);
}
