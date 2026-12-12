use chrono::{DateTime, TimeZone, Utc};

use crate::SessionLog;
use crate::record::{AssistantMessage, ClaudeLine, ClaudeRecord, TaskChanges};
use magic_island_domain::session::{Lane, Provider, Session};

fn at(minute: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 12, 10, 0, 0).unwrap()
        + chrono::TimeDelta::minutes(minute.into())
}

enum Line {
    Prompt(u32),
    Launch(u32, &'static str),
    EndTurn(u32),
    Queued(u32, &'static str),
    Notified(u32, &'static str),
}

fn claude_line(line: Line) -> ClaudeLine {
    let (record, tasks) = match line {
        Line::Prompt(minute) => (
            ClaudeRecord::Prompt { at: at(minute) },
            TaskChanges::default(),
        ),
        Line::Launch(minute, id) => (
            ClaudeRecord::ToolResult { at: at(minute) },
            TaskChanges {
                started: vec![id.to_string()],
                ..Default::default()
            },
        ),
        Line::EndTurn(minute) => (end_turn(minute), TaskChanges::default()),
        Line::Queued(minute, id) => (
            ClaudeRecord::Ignored {
                at: Some(at(minute)),
            },
            ended(id),
        ),
        Line::Notified(minute, id) => (ClaudeRecord::Prompt { at: at(minute) }, ended(id)),
    };
    ClaudeLine {
        cwd: None,
        record,
        tasks,
    }
}

fn ended(id: &str) -> TaskChanges {
    TaskChanges {
        ended: vec![id.to_string()],
        ..Default::default()
    }
}

fn end_turn(minute: u32) -> ClaudeRecord {
    ClaudeRecord::Assistant(AssistantMessage {
        at: at(minute),
        message_id: format!("msg_{minute}"),
        request_id: None,
        model: "claude-opus-5-5".to_string(),
        stop_reason: Some("end_turn".to_string()),
        usage: Default::default(),
        speed: Default::default(),
    })
}

fn session(lines: impl IntoIterator<Item = Line>) -> Session {
    let mut session = Session::new(Provider::Claude, "s".to_string());
    let mut log = SessionLog::default();
    for line in lines {
        session.apply_events(log.events(&Lane::Main, claude_line(line)));
    }
    session
}

fn running_at(session: &Session, minute: u32) -> bool {
    session.turn().running_since(at(minute)).is_some()
}

#[test]
fn a_turn_ended_while_a_background_task_runs_stays_running_for_thirty_quiet_minutes() {
    let waiting = session([Line::Prompt(0), Line::Launch(1, "b1"), Line::EndTurn(2)]);
    assert_eq!(
        (running_at(&waiting, 20), running_at(&waiting, 32)),
        (true, false)
    );
}

#[test]
fn the_wait_ends_when_the_last_background_task_reports() {
    let cases = [
        (Line::Queued(10, "b1"), false),
        (Line::Queued(10, "other"), true),
        (Line::Notified(10, "b1"), true),
    ];
    for (report, running) in cases {
        let finished = session([
            Line::Prompt(0),
            Line::Launch(1, "b1"),
            Line::EndTurn(2),
            report,
        ]);
        assert_eq!(running_at(&finished, 11), running);
    }
}

#[test]
fn a_turn_ended_after_the_task_reported_closes() {
    let finished = session([
        Line::Prompt(0),
        Line::Launch(1, "b1"),
        Line::EndTurn(2),
        Line::Notified(10, "b1"),
        Line::EndTurn(11),
    ]);
    assert!(!running_at(&finished, 12));
}

#[test]
fn a_task_that_reports_before_its_launch_result_does_not_hold_the_turn() {
    let instant = session([
        Line::Prompt(0),
        Line::Queued(1, "b1"),
        Line::Launch(1, "b1"),
        Line::EndTurn(2),
    ]);
    assert!(!running_at(&instant, 3));
}

#[test]
fn a_task_silent_past_the_limit_no_longer_holds_later_turns() {
    let resumed = session([
        Line::Prompt(0),
        Line::Launch(1, "b1"),
        Line::EndTurn(2),
        Line::Prompt(40),
        Line::EndTurn(41),
    ]);
    assert!(!running_at(&resumed, 42));
}
