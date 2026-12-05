mod subagents;

use crate::claude::record::ClaudeRecord;
use crate::island::fixtures::{
    OPUS, finished, link, linked, opencode_running, push, push_subagent, running, snapshot,
    sub_meta, titled, utc, within,
};
use crate::island::rows::*;
use crate::island::*;

#[test]
fn the_running_session_with_the_latest_activity_comes_first() {
    let late = running("late", OPUS, utc("2026-11-30T10:07:00Z"), 1);
    let early = running("early", OPUS, utc("2026-11-30T10:05:00Z"), 1);
    let snapshot = snapshot(&[early, late], &[], "2026-11-30T10:08:00Z", 0);
    assert_eq!(snapshot.rows.len(), 2);
    assert_eq!(snapshot.rows[0].name, "late");
    assert_eq!(
        snapshot.rows[0].last_activity,
        Some(utc("2026-11-30T10:07:00Z"))
    );
}

#[test]
fn a_running_session_from_yesterday_is_still_a_row() {
    let night = running("night", OPUS, utc("2026-12-01T23:58:00Z"), 2);
    let snapshot = snapshot(&[night], &[], "2026-12-02T00:03:00Z", 0);
    assert_eq!(snapshot.rows.len(), 1);
    assert_eq!(snapshot.rows[0].name, "night");
    match &snapshot.collapsed {
        Collapsed::Running {
            count, total_usd, ..
        } => {
            assert_eq!(*count, 1);
            assert!(within(*total_usd, 2.0), "{total_usd:?}");
        }
        other => panic!("expected a running collapse, got {other:?}"),
    }
}

#[test]
fn sub_rows_and_t3_children_are_ordered_together_by_their_start() {
    let mut parent = titled(
        finished("parent", OPUS, utc("2026-12-02T11:40:00Z"), 2),
        "thread",
    );
    push_subagent(
        &mut parent,
        "agent-early",
        [ClaudeRecord::Prompt {
            at: utc("2026-12-02T11:51:00Z"),
        }],
    );
    push_subagent(
        &mut parent,
        "agent-late",
        [ClaudeRecord::Prompt {
            at: utc("2026-12-02T11:55:00Z"),
        }],
    );
    parent.set_subagent_meta("agent-early", sub_meta(Some("s-early"), None, false));
    parent.set_subagent_meta("agent-late", sub_meta(Some("s-late"), None, false));
    let middle = titled(
        opencode_running("ses_t1", utc("2026-12-02T11:55:00Z"), 1),
        "t-late",
    );
    let last = titled(
        opencode_running("ses_t2", utc("2026-12-02T11:59:00Z"), 1),
        "t-last",
    );
    let links = [
        link((Provider::OpenCode, "ses_t1"), (Provider::Claude, "parent")),
        link((Provider::OpenCode, "ses_t2"), (Provider::Claude, "parent")),
    ];
    let snapshot = linked(&[parent, middle, last], &links, "2026-12-02T12:00:00Z");
    assert_eq!(snapshot.rows.len(), 1);
    let children = &snapshot.rows[0].children;
    let names: Vec<&str> = children.iter().map(|child| child.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "s-early".to_string(),
            "t-late".to_string(),
            "s-late".to_string(),
            "t-last".to_string()
        ]
    );
    assert_eq!(children[0].id, "parent/agent-early");
    assert_eq!(children[1].id, "ses_t1");
    assert_eq!(children[2].id, "parent/agent-late");
    assert_eq!(children[3].id, "ses_t2");
}

#[test]
fn ten_today_sessions_keep_eight_rows() {
    let sessions: Vec<Session> = (0..10)
        .map(|n| {
            finished(
                &format!("s{n}"),
                OPUS,
                utc(&format!("2026-11-30T10:0{n}:00Z")),
                1,
            )
        })
        .collect();
    let snapshot = snapshot(&sessions, &[], "2026-11-30T12:00:00Z", 0);
    assert_eq!(snapshot.rows.len(), MAX_ROWS);
}

#[test]
fn eight_today_sessions_all_get_a_row() {
    let sessions: Vec<Session> = (0..8)
        .map(|n| {
            finished(
                &format!("s{n}"),
                OPUS,
                utc(&format!("2026-11-30T10:0{n}:00Z")),
                1,
            )
        })
        .collect();
    let snapshot = snapshot(&sessions, &[], "2026-11-30T12:00:00Z", 0);
    assert_eq!(snapshot.rows.len(), MAX_ROWS);
}

#[test]
fn equal_activity_breaks_ties_by_name() {
    let at = utc("2026-11-30T10:00:00Z");
    let b = titled(finished("bb", OPUS, at, 1), "b");
    let a = titled(finished("aa", OPUS, at, 1), "a");
    let snapshot = snapshot(&[b, a], &[], "2026-11-30T12:00:00Z", 0);
    assert_eq!(snapshot.rows.len(), 2);
    assert_eq!(snapshot.rows[0].name, "a");
    assert_eq!(snapshot.rows[1].name, "b");
}

#[test]
fn a_session_without_model_shows_an_empty_model() {
    let mut silent = Session::new(Provider::Claude, "silent".to_string());
    push(
        &mut silent,
        [ClaudeRecord::Prompt {
            at: utc("2026-11-30T10:00:00Z"),
        }],
    );
    let snapshot = snapshot(&[silent], &[], "2026-11-30T10:05:00Z", 0);
    assert_eq!(snapshot.rows.len(), 1);
    assert_eq!(snapshot.rows[0].model, "");
}
