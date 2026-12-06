use super::*;
use std::fs;
use std::io::Write;

use chrono::TimeZone;
use magic_island_core::pricing::PriceTable;

pub(crate) const PARENT: &str = "01a23283-ce7f-7ac0-8c41-2b6ae605893c";
pub(crate) const CHILD: &str = "0b5e1c2d-3f4a-7b6c-8d9e-0f1a2b3c4d5e";

pub(crate) struct TempRoot {
    pub(crate) path: PathBuf,
}

impl TempRoot {
    pub(crate) fn new(name: &str) -> TempRoot {
        let path = std::env::temp_dir().join(format!(
            "magic-island-codex-store-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        TempRoot { path }
    }

    pub(crate) fn write(&self, relative: &str, content: &str) -> PathBuf {
        let path = self.path.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        path
    }

    pub(crate) fn append(&self, relative: &str, content: &str) {
        let mut file = fs::OpenOptions::new()
            .append(true)
            .open(self.path.join(relative))
            .unwrap();
        file.write_all(content.as_bytes()).unwrap();
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

pub(crate) fn rollout_name(uuid: &str) -> String {
    format!("rollout-2026-12-01T10-00-00-{uuid}.jsonl")
}

pub(crate) fn joined(lines: &[String]) -> String {
    lines.iter().map(|line| format!("{line}\n")).collect()
}

pub(crate) fn stamp(second: u32) -> String {
    format!("2026-12-01T10:00:{second:02}.000Z")
}

pub(crate) fn instant(second: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 1, 10, 0, second).unwrap()
}

pub(crate) fn line(second: u32, kind: &str, payload: &str) -> String {
    format!(
        r#"{{"type":"{kind}","timestamp":"{}","payload":{payload}}}"#,
        stamp(second)
    )
}

pub(crate) fn main_meta(id: &str) -> String {
    line(
        0,
        "session_meta",
        &format!(r#"{{"id":"{id}","cwd":"/work/app","source":"vscode"}}"#),
    )
}

pub(crate) fn child_meta(id: &str, parent: &str, nickname: &str) -> String {
    line(
        1,
        "session_meta",
        &format!(
            r#"{{"id":"{id}","cwd":"/work/app","parent_thread_id":"{parent}","agent_nickname":"{nickname}","source":{{"subagent":{{"thread_spawn":{{"parent_thread_id":"{parent}"}}}}}}}}"#
        ),
    )
}

pub(crate) fn turn_context() -> String {
    line(
        2,
        "turn_context",
        r#"{"model":"gpt-6.2-sol","service_tier":null}"#,
    )
}

pub(crate) fn task_started(second: u32) -> String {
    line(second, "event_msg", r#"{"type":"task_started"}"#)
}

pub(crate) fn task_ended(second: u32) -> String {
    line(second, "event_msg", r#"{"type":"task_complete"}"#)
}

pub(crate) fn usage(second: u32, response_id: &str) -> String {
    line(
        second,
        "token_usage_record",
        &format!(
            r#"{{"response_id":"{response_id}","usage":{{"input_tokens":1000000,"cached_input_tokens":0,"cache_write_input_tokens":0,"output_tokens":1000}}}}"#
        ),
    )
}

fn session<'a>(store: &'a CodexStore, id: &str) -> &'a Session {
    store
        .sessions()
        .find(|session| session.id() == id)
        .expect("session present")
}

pub(crate) fn ingest(store: &mut CodexStore, path: &Path) -> bool {
    store.ingest(path).unwrap()
}

#[test]
fn a_rollout_file_becomes_a_session() {
    let root = TempRoot::new("rollout");
    let path = root.write(
        &rollout_name(PARENT),
        &joined(&[
            main_meta(PARENT),
            turn_context(),
            task_started(3),
            line(
                4,
                "response_item",
                r#"{"type":"message","role":"user","content":[{"type":"input_text","text":"fix it"}]}"#,
            ),
            usage(5, "resp_1"),
            task_ended(6),
        ]),
    );
    let mut store = CodexStore::new();
    assert!(ingest(&mut store, &path));
    assert_eq!(store.sessions().count(), 1);
    let session = session(&store, PARENT);
    assert_eq!(session.provider(), Provider::Codex);
    assert_eq!(session.name(), "app");
    assert_eq!(session.model(), Some("gpt-6.2-sol"));
    assert_eq!(session.message_count(), 1);
    assert!(session.cost_total(&PriceTable::embedded()) > 0.0);
}

#[test]
fn a_subagent_file_joins_its_parent_session() {
    let root = TempRoot::new("subagent-joins");
    let parent = root.write(
        &rollout_name(PARENT),
        &joined(&[main_meta(PARENT), turn_context(), usage(3, "resp_p")]),
    );
    let child = root.write(
        &rollout_name(CHILD),
        &joined(&[
            child_meta(CHILD, PARENT, "Ada"),
            turn_context(),
            task_started(5),
            usage(6, "resp_c"),
        ]),
    );
    let mut store = CodexStore::new();
    ingest(&mut store, &parent);
    ingest(&mut store, &child);
    assert_eq!(store.sessions().count(), 1);
    let session = session(&store, PARENT);
    assert_eq!(session.message_count(), 2);
    let running = session.running_subagents(instant(7));
    assert_eq!(running.len(), 1);
    assert_eq!(running[0].name, "Ada");
}

#[test]
fn a_subagent_before_its_parent_creates_the_parent_session() {
    let root = TempRoot::new("subagent-first");
    let parent = root.write(
        &rollout_name(PARENT),
        &joined(&[main_meta(PARENT), turn_context(), usage(4, "resp_p")]),
    );
    let child = root.write(
        &rollout_name(CHILD),
        &joined(&[
            child_meta(CHILD, PARENT, "Ada"),
            turn_context(),
            usage(3, "resp_c"),
        ]),
    );
    let mut store = CodexStore::new();
    ingest(&mut store, &child);
    assert_eq!(store.sessions().count(), 1);
    assert_eq!(session(&store, PARENT).message_count(), 1);
    ingest(&mut store, &parent);
    assert_eq!(store.sessions().count(), 1);
    assert_eq!(session(&store, PARENT).message_count(), 2);
}

#[test]
fn a_subagent_file_seen_before_its_meta_line_joins_its_parent() {
    let child_lines = joined(&[
        child_meta(CHILD, PARENT, "Ada"),
        turn_context(),
        task_started(5),
        usage(6, "resp_c"),
    ]);
    let half_meta = child_lines.len() / 4;
    for (name, first_write) in [("empty", 0), ("half meta line", half_meta)] {
        let root = TempRoot::new("subagent-late-meta");
        let parent = root.write(
            &rollout_name(PARENT),
            &joined(&[main_meta(PARENT), turn_context(), usage(3, "resp_p")]),
        );
        let child = root.write(&rollout_name(CHILD), &child_lines[..first_write]);
        let mut store = CodexStore::new();
        ingest(&mut store, &parent);
        ingest(&mut store, &child);
        root.append(&rollout_name(CHILD), &child_lines[first_write..]);
        ingest(&mut store, &child);
        assert_eq!(store.sessions().count(), 1, "{name}");
        let session = session(&store, PARENT);
        assert_eq!(session.message_count(), 2, "{name}");
        let running = session.running_subagents(instant(7));
        assert_eq!(running.len(), 1, "{name}");
        assert_eq!(running[0].name, "Ada", "{name}");
    }
}

#[test]
fn appended_lines_are_read_once() {
    let root = TempRoot::new("appended");
    let path = root.write(
        &rollout_name(PARENT),
        &joined(&[main_meta(PARENT), turn_context(), usage(3, "resp_1")]),
    );
    let mut store = CodexStore::new();
    ingest(&mut store, &path);
    root.append(&rollout_name(PARENT), &format!("{}\n", usage(6, "resp_2")));
    assert!(ingest(&mut store, &path));
    assert_eq!(session(&store, PARENT).message_count(), 2);
    assert!(!ingest(&mut store, &path));
}

#[test]
fn a_rewritten_file_starts_its_lane_again() {
    let root = TempRoot::new("rewritten");
    let path = root.write(
        &rollout_name(PARENT),
        &joined(&[
            main_meta(PARENT),
            turn_context(),
            usage(3, "resp_1"),
            usage(4, "resp_2"),
        ]),
    );
    let mut store = CodexStore::new();
    ingest(&mut store, &path);
    assert_eq!(session(&store, PARENT).message_count(), 2);
    root.write(
        &rollout_name(PARENT),
        &joined(&[main_meta(PARENT), turn_context(), usage(5, "resp_3")]),
    );
    assert!(ingest(&mut store, &path));
    assert_eq!(session(&store, PARENT).message_count(), 1);
}

#[test]
fn a_broken_line_is_skipped() {
    let root = TempRoot::new("broken");
    let path = root.write(
        &rollout_name(PARENT),
        &joined(&[
            main_meta(PARENT),
            turn_context(),
            r#"{"type":"#.to_string(),
            usage(3, "resp_1"),
        ]),
    );
    let mut store = CodexStore::new();
    assert!(ingest(&mut store, &path));
    assert_eq!(store.skipped_lines(), 1);
    assert_eq!(session(&store, PARENT).message_count(), 1);
}

#[test]
fn file_session_id_reads_the_uuid() {
    let cases = [
        (
            "rollout-2026-12-01T18-50-28-01a23283-ce7f-7ac0-8c41-2b6ae605893c.jsonl",
            Some("01a23283-ce7f-7ac0-8c41-2b6ae605893c"),
        ),
        ("other.jsonl", Some("other")),
    ];
    for (name, expected) in cases {
        assert_eq!(
            file_session_id(Path::new(name)).as_deref(),
            expected,
            "{name}"
        );
    }
}

#[test]
fn forgetting_keeps_running_sessions_and_reads_a_dropped_file_again() {
    let root = TempRoot::new("forget");
    let running = root.write(
        &rollout_name(PARENT),
        &joined(&[main_meta(PARENT), turn_context(), task_started(3)]),
    );
    let finished = root.write(
        &rollout_name(CHILD),
        &joined(&[
            main_meta(CHILD),
            turn_context(),
            task_started(3),
            usage(4, "resp_c"),
            task_ended(5),
        ]),
    );
    let mut store = CodexStore::new();
    ingest(&mut store, &running);
    ingest(&mut store, &finished);
    assert_eq!(store.forget_inactive(instant(30), instant(40)), 1);
    let ids: Vec<&str> = store.sessions().map(|session| session.id()).collect();
    assert_eq!(ids, vec![PARENT]);
    root.append(&rollout_name(CHILD), &format!("{}\n", usage(50, "resp_d")));
    assert!(ingest(&mut store, &finished));
    assert_eq!(session(&store, CHILD).message_count(), 2);
}

pub(crate) const GRANDCHILD: &str = "0c6f2d3e-4a5b-7c6d-8e9f-1a2b3c4d5e6f";

#[test]
fn a_nested_subagent_joins_the_root_session_in_any_read_order() {
    let orders: [[usize; 3]; 4] = [[0, 1, 2], [2, 1, 0], [0, 2, 1], [2, 0, 1]];
    for order in orders {
        let root = TempRoot::new("nested");
        let files = [
            root.write(
                &rollout_name(PARENT),
                &joined(&[main_meta(PARENT), turn_context(), usage(3, "resp_p")]),
            ),
            root.write(
                &rollout_name(CHILD),
                &joined(&[
                    child_meta(CHILD, PARENT, "Ada"),
                    turn_context(),
                    usage(4, "resp_c"),
                ]),
            ),
            root.write(
                &rollout_name(GRANDCHILD),
                &joined(&[
                    child_meta(GRANDCHILD, CHILD, "Bob"),
                    turn_context(),
                    usage(5, "resp_g"),
                ]),
            ),
        ];
        let mut store = CodexStore::new();
        for index in order {
            ingest(&mut store, &files[index]);
        }
        let sessions: Vec<(&str, usize)> = store
            .sessions()
            .map(|session| (session.id(), session.message_count()))
            .collect();
        assert_eq!(sessions, vec![(PARENT, 3)], "{order:?}");
    }
}
