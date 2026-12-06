use crate::claude::SessionLog;
use crate::claude::record::ClaudeRecord;
use crate::island::fixtures::{
    OPUS, answer_at, assistant, dollars, finished, link, linked, push, push_subagent,
    running_collapse, running_with_output, snapshot, sub_meta, titled, utc, within,
};
use crate::island::*;
use crate::session::{Lane, SessionEvent, SessionTotals};
use crate::turn::TurnEvent;

#[test]
fn a_running_subagent_makes_an_idle_session_show_as_running() {
    let mut quiet = finished("quiet", OPUS, utc("2026-12-02T11:50:00Z"), 1);
    let mut quiet_log = SessionLog::default();
    push_subagent(
        &mut quiet,
        &mut quiet_log,
        "a",
        [
            ClaudeRecord::Prompt {
                at: utc("2026-12-02T11:56:00Z"),
            },
            assistant(utc("2026-12-02T11:57:00Z"), "msg_sub", OPUS, false, 0),
        ],
    );
    let snapshot = snapshot(&[quiet], &[], "2026-12-02T11:59:00Z", 0);
    assert_eq!(snapshot.rows.len(), 1);
    assert_eq!(
        snapshot.rows[0].running_since,
        Some(utc("2026-12-02T11:56:00Z"))
    );
    match &snapshot.collapsed {
        Collapsed::Running { count, .. } => assert_eq!(*count, 1),
        other => panic!("expected a running collapse, got {other:?}"),
    }
}

fn running_subagent(
    session: &mut Session,
    log: &mut SessionLog,
    agent: &str,
    started: DateTime<Utc>,
    ended: DateTime<Utc>,
    output: u64,
) {
    push_subagent(
        session,
        log,
        agent,
        [
            ClaudeRecord::Prompt { at: started },
            answer_at(ended, "msg_sub", false, output),
        ],
    );
}

#[test]
fn a_running_claude_subagent_shows_as_a_named_sub_row() {
    let now = utc("2026-12-02T12:00:00Z");
    let mut parent = finished("parent", OPUS, utc("2026-12-02T11:50:00Z"), 2);
    let mut parent_log = SessionLog::default();
    running_subagent(
        &mut parent,
        &mut parent_log,
        "agent-a1",
        now - TimeDelta::seconds(60),
        now - TimeDelta::seconds(30),
        600,
    );
    parent.set_subagent_meta(
        "agent-a1",
        sub_meta(Some("44 Usage window UX fixes"), None, false),
    );
    let snapshot = snapshot(&[parent], &[], "2026-12-02T12:00:00Z", 0);
    assert_eq!(snapshot.rows.len(), 1);
    let children = &snapshot.rows[0].children;
    assert_eq!(children.len(), 1, "{children:?}");
    assert_eq!(children[0].id, "parent/agent-a1");
    assert_eq!(children[0].name, "44 Usage window UX fixes");
    assert_eq!(children[0].provider, Provider::Claude);
    assert_eq!(children[0].model, "opus");
    assert_eq!(
        children[0].running_since,
        Some(now - TimeDelta::seconds(60))
    );
    assert_eq!(
        children[0].last_activity,
        Some(now - TimeDelta::seconds(30))
    );
    assert!(within(
        children[0].tokens_per_second.unwrap_or_default(),
        20.0
    ));
    assert!(children[0].children.is_empty());
}

#[test]
fn a_subagent_without_meta_is_named_subagent() {
    let now = utc("2026-12-02T12:00:00Z");
    let mut parent = finished("parent", OPUS, utc("2026-12-02T11:50:00Z"), 2);
    let mut parent_log = SessionLog::default();
    running_subagent(
        &mut parent,
        &mut parent_log,
        "agent-a1",
        now - TimeDelta::seconds(60),
        now - TimeDelta::seconds(30),
        600,
    );
    let snapshot = snapshot(&[parent], &[], "2026-12-02T12:00:00Z", 0);
    let children = &snapshot.rows[0].children;
    assert_eq!(children.len(), 1, "{children:?}");
    assert_eq!(children[0].name, "subagent");
    assert_eq!(children[0].model, "opus");
}

#[test]
fn a_subagent_with_only_a_prompt_takes_its_model_from_meta() {
    let now = utc("2026-12-02T12:00:00Z");
    let mut parent = finished("parent", OPUS, utc("2026-12-02T11:50:00Z"), 2);
    let mut parent_log = SessionLog::default();
    push_subagent(
        &mut parent,
        &mut parent_log,
        "agent-a1",
        [ClaudeRecord::Prompt {
            at: now - TimeDelta::minutes(2),
        }],
    );
    parent.set_subagent_meta(
        "agent-a1",
        sub_meta(None, Some("qwen3.8-flash-next"), false),
    );
    let snapshot = snapshot(&[parent], &[], "2026-12-02T12:00:00Z", 0);
    let children = &snapshot.rows[0].children;
    assert_eq!(children.len(), 1, "{children:?}");
    assert_eq!(children[0].name, "subagent");
    assert_eq!(children[0].model, "qwen3.8-flash-next");
    assert_eq!(children[0].tokens_per_second, None);
    assert_eq!(children[0].last_activity, Some(now - TimeDelta::minutes(2)));
}

#[test]
fn a_subagent_row_disappears_when_meta_marks_it_finished() {
    let now = utc("2026-12-02T12:00:00Z");
    let worker = |finished_flag: bool| {
        let mut parent = finished("parent", OPUS, utc("2026-12-02T11:50:00Z"), 2);
        let mut parent_log = SessionLog::default();
        running_subagent(
            &mut parent,
            &mut parent_log,
            "agent-a1",
            now - TimeDelta::seconds(60),
            now - TimeDelta::seconds(30),
            600,
        );
        parent.set_subagent_meta("agent-a1", sub_meta(Some("worker"), None, finished_flag));
        parent
    };
    let before = snapshot(&[worker(false)], &[], "2026-12-02T12:00:00Z", 0);
    assert_eq!(before.rows[0].children.len(), 1);
    assert!(before.rows[0].running_since.is_some());
    let after = snapshot(&[worker(true)], &[], "2026-12-02T12:00:00Z", 0);
    assert!(after.rows[0].children.is_empty(), "{:?}", after.rows[0]);
    assert!(after.rows[0].running_since.is_some());
}

#[test]
fn the_parent_row_cost_still_includes_its_subagent_money() {
    let now = utc("2026-12-02T12:00:00Z");
    let mut parent = finished("parent", OPUS, utc("2026-12-02T11:50:00Z"), 2);
    let mut parent_log = SessionLog::default();
    push_subagent(
        &mut parent,
        &mut parent_log,
        "agent-a1",
        [
            ClaudeRecord::Prompt {
                at: now - TimeDelta::minutes(2),
            },
            assistant(
                utc("2026-12-02T11:59:00Z"),
                "msg_sub",
                OPUS,
                false,
                dollars(3),
            ),
        ],
    );
    let snapshot = snapshot(&[parent], &[], "2026-12-02T12:00:00Z", 0);
    assert!(
        within(snapshot.rows[0].cost_usd, 5.0),
        "{:?}",
        snapshot.rows[0].cost_usd
    );
    let children = &snapshot.rows[0].children;
    assert_eq!(children.len(), 1, "{children:?}");
    assert!(
        within(children[0].cost_usd, 3.0),
        "{:?}",
        children[0].cost_usd
    );
}

#[test]
fn a_child_with_a_closed_turn_counts_only_its_running_subagent() {
    let now = utc("2026-12-02T12:00:00Z");
    let child_with_subagent = || {
        let mut child = finished("child", OPUS, now - TimeDelta::minutes(5), 1);
        let mut child_log = SessionLog::default();
        running_subagent(
            &mut child,
            &mut child_log,
            "agent-bg",
            now - TimeDelta::seconds(60),
            now - TimeDelta::seconds(30),
            600,
        );
        child
    };
    let parent = titled(
        finished("parent", OPUS, now - TimeDelta::minutes(15), 2),
        "thread",
    );
    let links = [link(
        (Provider::Claude, "child"),
        (Provider::Claude, "parent"),
    )];
    let thread = linked(
        &[parent, child_with_subagent()],
        &links,
        "2026-12-02T12:00:00Z",
    );
    assert_eq!(thread.rows.len(), 1);
    assert_eq!(thread.rows[0].children.len(), 2);
    let (_, _, count) = running_collapse(&thread);
    assert_eq!(
        count, 1,
        "the child's own turn is closed, only its background subagent works"
    );
    assert!(
        within(thread.combined.unwrap_or_default(), 20.0),
        "Combined counts the one working agent: {:?}",
        thread.combined
    );
    let alone = snapshot(&[child_with_subagent()], &[], "2026-12-02T12:00:00Z", 0);
    let (_, _, count) = running_collapse(&alone);
    assert_eq!(
        count, 1,
        "the same session as a root must count the same one agent"
    );
}

#[test]
fn a_thread_counts_its_busy_opencode_sub_sessions_beside_the_main_turn() {
    let now = utc("2026-12-02T12:00:00Z");
    let main = |closing: bool| {
        let mut session = Session::new(Provider::OpenCode, "ses_main".to_string());
        let mut session_log = SessionLog::default();
        push(
            &mut session,
            &mut session_log,
            [
                ClaudeRecord::Prompt {
                    at: now - TimeDelta::minutes(2),
                },
                answer_at(now - TimeDelta::seconds(10), "msg_1", closing, 1_200),
            ],
        );
        session.apply_event(SessionEvent::Turn {
            lane: Lane::Child("ses_c1".to_string()),
            event: TurnEvent::Open(now - TimeDelta::seconds(40)),
        });
        session.apply_event(SessionEvent::Turn {
            lane: Lane::Child("ses_c2".to_string()),
            event: TurnEvent::Open(now - TimeDelta::seconds(30)),
        });
        session
    };
    let working = snapshot(&[main(false)], &[], "2026-12-02T12:00:00Z", 0);
    let (_, _, count) = running_collapse(&working);
    assert_eq!(
        count, 3,
        "the main turn plus its two busy sub-sessions are three agents"
    );
    let resting = snapshot(&[main(true)], &[], "2026-12-02T12:00:00Z", 0);
    let (_, _, count) = running_collapse(&resting);
    assert_eq!(
        count, 2,
        "with the main turn closed only the two busy sub-sessions work"
    );
}

#[test]
fn busy_opencode_sub_sessions_show_as_child_rows_matching_the_count() {
    let now = utc("2026-12-02T12:00:00Z");
    let main = |closing: bool| {
        let mut session = Session::new(Provider::OpenCode, "ses_main".to_string());
        let mut session_log = SessionLog::default();
        push(
            &mut session,
            &mut session_log,
            [
                ClaudeRecord::Prompt {
                    at: now - TimeDelta::minutes(2),
                },
                answer_at(now - TimeDelta::seconds(10), "msg_1", closing, 1_200),
            ],
        );
        session.apply_event(SessionEvent::Turn {
            lane: Lane::Child("ses_c1".to_string()),
            event: TurnEvent::Open(now - TimeDelta::seconds(40)),
        });
        session.apply_event(SessionEvent::Turn {
            lane: Lane::Child("ses_c2".to_string()),
            event: TurnEvent::Open(now - TimeDelta::seconds(30)),
        });
        session.apply_event(SessionEvent::Title {
            lane: Lane::Child("ses_c1".to_string()),
            title: "explore the parser".to_string(),
        });
        session.apply_event(SessionEvent::Totals {
            lane: Lane::Child("ses_c1".to_string()),
            totals: Some(SessionTotals {
                model: Some("gateway/qwen3.8-flash-next".to_string()),
                reported_cost: 0.25,
            }),
        });
        session
    };
    let working = snapshot(&[main(false)], &[], "2026-12-02T12:00:00Z", 0);
    let (_, _, count) = running_collapse(&working);
    let children = &working.rows[0].children;
    assert_eq!(children.len() + 1, count, "{children:?}");
    assert_eq!(children[0].id, "ses_main/ses_c1");
    assert_eq!(children[0].name, "explore the parser");
    assert_eq!(children[0].model, "qwen3.8-flash-next");
    assert!(within(children[0].cost_usd, 0.25));
    assert_eq!(children[1].name, "sub-session");
    assert_eq!(
        children[1].running_since,
        Some(now - TimeDelta::seconds(30))
    );

    let resting = snapshot(&[main(true)], &[], "2026-12-02T12:00:00Z", 0);
    let (_, _, count) = running_collapse(&resting);
    assert_eq!(resting.rows[0].children.len(), count);
}

#[test]
fn a_thread_whose_only_worker_is_a_subagent_marked_finished_still_counts_one() {
    let now = utc("2026-12-02T12:00:00Z");
    let mut parent = finished("parent", OPUS, now - TimeDelta::minutes(10), 2);
    let mut parent_log = SessionLog::default();
    running_subagent(
        &mut parent,
        &mut parent_log,
        "agent-a1",
        now - TimeDelta::seconds(60),
        now - TimeDelta::seconds(30),
        600,
    );
    parent.set_subagent_meta("agent-a1", sub_meta(Some("worker"), None, true));
    let snapshot = snapshot(&[parent], &[], "2026-12-02T12:00:00Z", 0);
    assert!(
        snapshot.rows[0].children.is_empty(),
        "{:?}",
        snapshot.rows[0]
    );
    let (_, _, count) = running_collapse(&snapshot);
    assert_eq!(
        count, 1,
        "the thread still shows as running, so at least one agent works in it"
    );
}

#[test]
fn the_running_count_adds_the_main_session_and_its_running_subagents() {
    let now = utc("2026-12-02T12:00:00Z");
    let mut parent = running_with_output(
        Provider::Claude,
        "parent",
        now - TimeDelta::seconds(70),
        now - TimeDelta::seconds(10),
        1_200,
    );
    let mut parent_log = SessionLog::default();
    for agent in ["agent-a1", "agent-a2"] {
        push_subagent(
            &mut parent,
            &mut parent_log,
            agent,
            [
                ClaudeRecord::Prompt {
                    at: now - TimeDelta::seconds(50),
                },
                answer_at(now - TimeDelta::seconds(20), agent, false, 300),
            ],
        );
    }
    let snapshot = snapshot(&[parent], &[], "2026-12-02T12:00:00Z", 0);
    let (_, _, count) = running_collapse(&snapshot);
    assert_eq!(
        count, 3,
        "one main session and two running subagents are three agents"
    );
}
