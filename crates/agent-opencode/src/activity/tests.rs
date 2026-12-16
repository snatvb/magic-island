use std::fs;

use chrono::{DateTime, Utc};

use super::{BusyRun, OpenCodeActivity, read_activity};
use crate::BUSY_TIMEOUT;
use crate::fixtures::{FixturePart, create_fixture_db, insert_part};

const BUSY: i64 = 1_796_000_000_000;

fn utc(ms: i64) -> DateTime<Utc> {
    DateTime::from_timestamp_millis(ms).expect("valid millis")
}

fn after_busy(seconds: i64) -> i64 {
    BUSY + seconds * 1_000
}

fn tool(status: &str) -> String {
    format!(r#"{{"type":"tool","name":"shell","state":{{"status":"{status}"}}}}"#)
}

struct Part<'a> {
    created_s: i64,
    updated_s: i64,
    kind: &'a str,
    data: &'a str,
}

struct Case<'a> {
    name: &'a str,
    parts: Vec<Part<'a>>,
    last_part_s: Option<i64>,
    tool_running: bool,
}

fn part<'a>(created_s: i64, updated_s: i64, kind: &'a str, data: &'a str) -> Part<'a> {
    Part {
        created_s,
        updated_s,
        kind,
        data,
    }
}

#[test]
fn a_turn_reports_its_newest_part_and_whether_a_tool_still_runs() {
    let running = tool("running");
    let completed = tool("completed");
    let failed = tool("error");
    let cases = [
        Case {
            name: "none",
            parts: Vec::new(),
            last_part_s: None,
            tool_running: false,
        },
        Case {
            name: "done",
            parts: vec![part(10, 90, "tool", &completed), part(20, 30, "text", "{}")],
            last_part_s: Some(90),
            tool_running: false,
        },
        Case {
            name: "running",
            parts: vec![
                part(10, 20, "tool", &running),
                part(30, 40, "tool", &failed),
            ],
            last_part_s: Some(40),
            tool_running: true,
        },
        Case {
            name: "old",
            parts: vec![part(-50, -40, "tool", &running)],
            last_part_s: None,
            tool_running: false,
        },
    ];
    for case in cases {
        let dir = std::env::temp_dir().join(format!(
            "magic-island-oc-activity-{}-{}",
            case.name,
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let db = dir.join("activity.db");
        let connection = create_fixture_db(&db, false);
        for (ordinal, part) in case.parts.iter().enumerate() {
            insert_part(
                &connection,
                &FixturePart {
                    message_id: "m1",
                    session_id: "s1",
                    ordinal: ordinal as i64,
                    kind: part.kind,
                    created: after_busy(part.created_s),
                    updated: after_busy(part.updated_s),
                    data: part.data,
                },
            );
        }
        let run = BusyRun {
            id: "s1".to_string(),
            since: utc(BUSY),
        };
        let activity = read_activity(&db, &[run], BUSY_TIMEOUT).expect("the parts read");
        assert_eq!(
            activity,
            [OpenCodeActivity {
                session_id: "s1".to_string(),
                last_part: case.last_part_s.map(|seconds| utc(after_busy(seconds))),
                tool_running: case.tool_running,
            }],
            "{}",
            case.name
        );
        drop(connection);
        let _ = fs::remove_dir_all(&dir);
    }
}
