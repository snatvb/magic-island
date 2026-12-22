use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::program::locate_program;
use super::*;

const PERCENT_TOLERANCE: f64 = 1e-9;
const NOW_MS: i64 = 1797956910000;

fn now() -> DateTime<Utc> {
    DateTime::from_timestamp_millis(NOW_MS).expect("a valid instant")
}

fn answer(body: &str) -> String {
    format!(r#"{{"jsonrpc":"2.0","id":2,{body}}}"#)
}

fn same_percent(actual: f64, expected: f64) -> bool {
    (actual - expected).abs() < PERCENT_TOLERANCE
}

fn binary(dir: &str, name: &str) -> PathBuf {
    PathBuf::from(dir).join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
}

#[test]
fn usage_answers_become_one_window() {
    let rows: [(&str, LimitKind, u32, f64, Option<i64>); 14] = [
        (
            r#""result":{"kind":"planUsage","plan":"Premium","period":"weekly","usedPercent":71.09425785482124,"resetsAtMs":1796866885564,"onDemand":{"mode":"unlimited","usedCents":0},"partialFailure":null}"#,
            LimitKind::SevenDay,
            10080,
            71.09425785482124,
            Some(1796866885564),
        ),
        (
            r#""result":{"kind":"planUsage","period":"monthly","usedPercent":55.7}"#,
            LimitKind::Month,
            43200,
            55.7,
            None,
        ),
        (
            r#""result":{"kind":"planUsage","period":null,"usedPercent":0.0}"#,
            LimitKind::Month,
            43200,
            0.0,
            None,
        ),
        (
            r#""result":{"kind":"planUsage","plan":"Free","period":null,"usedPercent":0.0,"resetsAtMs":1798558470874,"onDemand":{"mode":"disabled"},"partialFailure":null}"#,
            LimitKind::SevenDay,
            10080,
            0.0,
            Some(1798558470874),
        ),
        (
            r#""result":{"kind":"planUsage","period":null,"usedPercent":0.0,"resetsAtMs":1798648110000}"#,
            LimitKind::SevenDay,
            10080,
            0.0,
            Some(1798648110000),
        ),
        (
            r#""result":{"kind":"planUsage","period":null,"usedPercent":0.0,"resetsAtMs":1798648110001}"#,
            LimitKind::Month,
            43200,
            0.0,
            Some(1798648110001),
        ),
        (
            r#""result":{"kind":"planUsage","usedPercent":0.0}"#,
            LimitKind::Month,
            43200,
            0.0,
            None,
        ),
        (
            r#""result":{"kind":"planUsage","period":"weekly","usedPercent":100}"#,
            LimitKind::SevenDay,
            10080,
            100.0,
            None,
        ),
        (
            r#""result":{"kind":"planUsage","period":"weekly","usedPercent":130}"#,
            LimitKind::SevenDay,
            10080,
            100.0,
            None,
        ),
        (
            r#""result":{"kind":"planUsage","period":"weekly","usedPercent":-1}"#,
            LimitKind::SevenDay,
            10080,
            0.0,
            None,
        ),
        (
            r#""result":{"kind":"planUsage","period":"weekly","usedPercent":10,"resetsAtMs":null}"#,
            LimitKind::SevenDay,
            10080,
            10.0,
            None,
        ),
        (
            r#""result":{"kind":"planUsage","period":"weekly","usedPercent":10}"#,
            LimitKind::SevenDay,
            10080,
            10.0,
            None,
        ),
        (
            r#""result":{"kind":"planUsage","period":"weekly","usedPercent":10,"resetsAtMs":0}"#,
            LimitKind::SevenDay,
            10080,
            10.0,
            None,
        ),
        (
            r#""result":{"kind":"planUsage","period":"weekly","usedPercent":10,"resetsAtMs":-5}"#,
            LimitKind::SevenDay,
            10080,
            10.0,
            None,
        ),
    ];
    for (body, kind, window_minutes, used_percent, resets_at_ms) in rows {
        let line = answer(body);
        let windows = parse_grok_usage(&line, now()).unwrap_or_else(|err| panic!("{body}: {err}"));
        let [window] = windows.as_slice() else {
            panic!("{body}: expected one window, got {windows:?}");
        };
        assert_eq!(window.kind, kind, "{body}");
        assert_eq!(window.window_minutes, window_minutes, "{body}");
        assert!(
            same_percent(window.used_percent, used_percent),
            "{body}: {}",
            window.used_percent
        );
        assert_eq!(
            window.resets_at.map(|at| at.timestamp_millis()),
            resets_at_ms,
            "{body}"
        );
    }
}

#[test]
fn unusable_answers_name_their_reason() {
    let rows: [(String, &str); 11] = [
        (
            answer(r#""result":{"kind":"managedByTeam"}"#),
            "Limits are managed by your team.",
        ),
        (
            answer(r#""result":{"kind":"apiKey"}"#),
            "This login has no plan limits (apiKey).",
        ),
        (
            answer(r#""result":{"kind":"planUsage","period":"daily","usedPercent":10}"#),
            "invalid usage response: unknown period daily",
        ),
        (
            answer(r#""result":{"kind":"planUsage","period":"weekly","usedPercent":null}"#),
            "invalid usage response: no usage percentage",
        ),
        (
            answer(r#""result":{"kind":"planUsage","period":"weekly"}"#),
            "invalid usage response: no usage percentage",
        ),
        (
            answer(r#""result":{"period":"weekly","usedPercent":10}"#),
            "invalid usage response: no usage in the answer",
        ),
        (
            answer(
                r#""error":{"code":-32000,"message":"Authentication required","data":"noLogin"}"#,
            ),
            "Not signed in. Run grok login.",
        ),
        (
            answer(r#""error":{"code":-32601,"message":"Method not found"}"#),
            "Update Grok Build: grok update --channel unified",
        ),
        (
            answer(r#""error":{"code":-32603,"message":"boom","data":{"detail":1}}"#),
            "boom",
        ),
        (
            answer(r#""error":{"code":-32603}"#),
            "invalid usage response: unknown error",
        ),
        (
            r#"{"jsonrpc":"2.0","id":2}"#.to_string(),
            "invalid usage response: no usage in the answer",
        ),
    ];
    for (line, message) in rows {
        let error = parse_grok_usage(&line, now()).expect_err(&line);
        assert_eq!(error.to_string(), message, "{line}");
    }
}

#[test]
fn only_an_answer_to_the_usage_request_is_an_answer() {
    let rows = [
        (
            r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}"#,
            false,
        ),
        (
            r#"{"jsonrpc":"2.0","method":"session/update","params":{}}"#,
            false,
        ),
        (
            r#"{"jsonrpc":"2.0","id":"2","result":{"kind":"planUsage"}}"#,
            false,
        ),
        (
            r#"{"jsonrpc":"2.0","id":2,"result":{"kind":"planUsage","usedPercent":1.0}}"#,
            true,
        ),
        (r#"{"jsonrpc":"2.0","id":2,"error":{"code":-32601}}"#, true),
    ];
    let probe = GrokLimits::new(PathBuf::from("grok"));
    for (line, expected) in rows {
        assert_eq!(probe.is_answer(line), expected, "{line}");
    }
}

#[test]
fn program_is_found_on_path_then_local_bin_then_grok_home() {
    let usr_bin = binary("/usr/bin", "grok");
    let local_bin = binary("/home/u/.local/bin", "grok");
    let grok_home = binary("/home/u/.grok/bin", "grok");
    let rows = [
        (
            vec![usr_bin.clone(), local_bin.clone(), grok_home.clone()],
            Some(usr_bin.clone()),
        ),
        (
            vec![local_bin.clone(), grok_home.clone()],
            Some(local_bin.clone()),
        ),
        (vec![grok_home.clone()], Some(grok_home.clone())),
        (Vec::new(), None),
        (
            vec![
                binary("/usr/bin", "agent"),
                binary("/usr/bin", "cursor-agent"),
                binary("/home/u/.local/bin", "agent"),
                binary("/home/u/.grok/bin", "agent"),
            ],
            None,
        ),
    ];
    for (present, expected) in rows {
        let found = locate_program(
            Some(OsString::from("/usr/bin")),
            Some(OsString::from("/home/u")),
            |path: &Path| present.iter().any(|candidate| candidate.as_path() == path),
        );
        assert_eq!(found, expected, "{present:?}");
    }
}

#[test]
fn flag_wins_and_logs_dir_disables_the_search() {
    let rows = [
        (Some("/opt/grok"), None, Some(PathBuf::from("/opt/grok"))),
        (
            Some("/opt/grok"),
            Some("/logs"),
            Some(PathBuf::from("/opt/grok")),
        ),
        (None, Some("/logs"), None),
    ];
    for (flag, logs_dir, expected) in rows {
        let found = grok_program(
            flag.map(Path::new),
            logs_dir.map(Path::new),
            "HOME",
            |_: &str| None::<OsString>,
        );
        assert_eq!(found, expected, "flag {flag:?}, logs dir {logs_dir:?}");
    }
}

#[test]
fn the_probe_starts_the_stdio_agent_and_asks_it_for_account_usage() {
    let probe = GrokLimits::new(PathBuf::from("/opt/grok"));
    let command = probe.command().expect("the program is known");
    assert_eq!(command.program, PathBuf::from("/opt/grok"));
    assert_eq!(command.args, ["agent", "--no-leader", "stdio"]);
    assert_eq!(
        command.env,
        [("GROK_DISABLE_AUTOUPDATER".to_string(), OsString::from("1"))]
    );
    let requests: Vec<Value> = probe
        .requests()
        .iter()
        .map(|line| serde_json::from_str(line).expect("a request is one json line"))
        .collect();
    let sent: Vec<(&Value, &Value)> = requests
        .iter()
        .map(|request| (&request["id"], &request["method"]))
        .collect();
    assert_eq!(
        sent,
        [
            (&json!(1), &json!("initialize")),
            (&json!(2), &json!("_x.ai/account/usage")),
        ]
    );
    assert_eq!(requests[0]["params"]["protocolVersion"], json!(1));
}
