mod machines;
mod subagents;
mod tokens;

use crate::fixtures::{
    OPUS, finished, link, linked, opencode_running, push, push_subagent, running, running_collapse,
    snapshot, snapshot_in, sub_meta, titled, utc, within,
};
use crate::rows::*;
use magic_island_domain::period::Period;
use magic_island_domain::session::script::{Script, Step};

#[test]
fn running_rows_order_by_period_cost_then_name() {
    let late = running("late", OPUS, utc("2026-11-30T10:07:00Z"), 1);
    let early = running("early", OPUS, utc("2026-11-30T10:05:00Z"), 1);
    let big = running("big", OPUS, utc("2026-11-30T10:01:00Z"), 3);
    let idle = finished("idle", OPUS, utc("2026-11-30T10:07:30Z"), 9);
    let snapshot = snapshot(&[late, early, big, idle], &[], "2026-11-30T10:08:00Z", 0);
    let names: Vec<&str> = snapshot.rows.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(names, ["big", "early", "late", "idle"]);
}

#[test]
fn idle_rows_order_by_recent_activity() {
    let old = finished("old", OPUS, utc("2026-11-30T10:00:00Z"), 1);
    let new = finished("new", OPUS, utc("2026-11-30T10:30:00Z"), 1);
    let snapshot = snapshot(&[old, new], &[], "2026-11-30T12:00:00Z", 0);
    let names: Vec<&str> = snapshot.rows.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(names, ["new", "old"]);
}

#[test]
fn a_running_session_from_yesterday_keeps_its_row_and_costs_what_the_period_holds() {
    for (period, expected) in [
        (Period::Today, 0.0),
        (Period::Hours24, 2.0),
        (Period::Days7, 2.0),
    ] {
        let night = running("night", OPUS, utc("2026-12-01T23:58:00Z"), 2);
        let snapshot = snapshot_in(&[night], "2026-12-02T00:03:00Z", period);
        assert_eq!(snapshot.rows.len(), 1, "{period:?}");
        assert_eq!(snapshot.rows[0].name, "night", "{period:?}");
        assert!(
            within(snapshot.rows[0].cost_usd, expected),
            "{period:?}: {:?}",
            snapshot.rows[0].cost_usd
        );
        let (_, _, count) = running_collapse(&snapshot);
        assert_eq!(count, 1, "{period:?}");
    }
}

#[test]
fn a_session_is_listed_when_its_last_activity_is_inside_the_period() {
    let night = finished("night", OPUS, utc("2026-12-01T23:00:00Z"), 1);
    for (period, listed) in [
        (Period::Today, 0),
        (Period::Hours24, 1),
        (Period::Days7, 1),
        (Period::Days30, 1),
    ] {
        let snapshot = snapshot_in(std::slice::from_ref(&night), "2026-12-02T10:00:00Z", period);
        assert_eq!(snapshot.rows.len(), listed, "{period:?}");
    }
}

#[test]
fn sub_rows_and_t3_children_are_ordered_together_by_their_start() {
    let mut parent = titled(
        finished("parent", OPUS, utc("2026-12-02T11:40:00Z"), 2),
        "thread",
    );
    let mut parent_script = Script::default();
    push_subagent(
        &mut parent,
        &mut parent_script,
        "agent-early",
        [Step::Prompt {
            at: utc("2026-12-02T11:51:00Z"),
        }],
    );
    push_subagent(
        &mut parent,
        &mut parent_script,
        "agent-late",
        [Step::Prompt {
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
fn sessions_over_the_limit_keep_the_eight_most_recent() {
    let cases: &[(usize, &[&str])] = &[
        (9, &["s8", "s7", "s6", "s5", "s4", "s3", "s2", "s1"]),
        (10, &["s9", "s8", "s7", "s6", "s5", "s4", "s3", "s2"]),
    ];
    for (count, expected) in cases {
        let sessions: Vec<Session> = (0..*count)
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
        let ids: Vec<&str> = snapshot.rows.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(ids, *expected, "{count} sessions");
    }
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
    let mut silent_script = Script::default();
    push(
        &mut silent,
        &mut silent_script,
        [Step::Prompt {
            at: utc("2026-11-30T10:00:00Z"),
        }],
    );
    let snapshot = snapshot(&[silent], &[], "2026-11-30T10:05:00Z", 0);
    assert_eq!(snapshot.rows.len(), 1);
    assert_eq!(snapshot.rows[0].model, "");
}

#[test]
fn listed_rows_are_the_first_eight_in_row_order() {
    let row = |id: &str, cost_usd: f64, running: bool, last_activity: &str| SessionRow {
        cost_usd,
        running_since: running.then(|| utc("2026-11-30T10:00:00Z")),
        last_activity: Some(utc(last_activity)),
        ..SessionRow::new(Provider::Claude, id)
    };
    let early = "2026-11-30T10:05:00Z";
    let late = "2026-11-30T11:00:00Z";
    let rows = vec![
        row("idle-old", 9.0, false, early),
        row("idle-new-b", 1.0, false, late),
        row("idle-new-a", 1.0, false, late),
        row("cheap", 1.0, true, early),
        row("rich", 7.0, true, early),
        row("middle-b", 3.0, true, early),
        row("middle-a", 3.0, true, early),
        row("poor", 0.5, true, early),
        row("free", 0.0, true, early),
    ];
    let ids: Vec<String> = listed(rows).into_iter().map(|row| row.id).collect();
    assert_eq!(
        ids,
        [
            "rich",
            "middle-a",
            "middle-b",
            "cheap",
            "poor",
            "free",
            "idle-new-a",
            "idle-new-b",
        ]
    );
}
