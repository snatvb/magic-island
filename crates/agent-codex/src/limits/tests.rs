use super::*;

const RESETS_AT: i64 = 1_796_126_400;

fn resets_at() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-12-01T12:00:00+00:00")
        .unwrap()
        .with_timezone(&Utc)
}

fn window(kind: LimitKind, used_percent: f64, window_minutes: u32) -> LimitWindow {
    LimitWindow {
        kind,
        used_percent,
        window_minutes,
        resets_at: Some(resets_at()),
    }
}

fn window_json(window_minutes: u32, used_percent: &str) -> String {
    format!(
        r#"{{"usedPercent":{used_percent},"windowDurationMins":{window_minutes},"resetsAt":{RESETS_AT}}}"#
    )
}

fn answer(result: &str) -> String {
    format!(r#"{{"id":2,"result":{result}}}"#)
}

#[test]
fn parses_the_windows_of_each_plan() {
    let plans = [
        (
            r#""limitId":"codex","#,
            window_json(300, "23"),
            window_json(10080, "18.5"),
            vec![
                window(LimitKind::FiveHour, 23.0, 300),
                window(LimitKind::SevenDay, 18.5, 10080),
            ],
        ),
        (
            r#""limitId":"codex","#,
            window_json(43200, "0"),
            "null".to_string(),
            vec![window(LimitKind::Month, 0.0, 43200)],
        ),
        (
            r#""limitId":"codex","#,
            window_json(300, "140"),
            window_json(10080, "-5"),
            vec![
                window(LimitKind::FiveHour, 100.0, 300),
                window(LimitKind::SevenDay, 0.0, 10080),
            ],
        ),
        (
            "",
            window_json(43200, "12"),
            "null".to_string(),
            vec![window(LimitKind::Month, 12.0, 43200)],
        ),
    ];
    for (limit_id, primary, secondary, expected) in plans {
        let line = answer(&format!(
            r#"{{"rateLimits":{{{limit_id}"primary":{primary},"secondary":{secondary}}}}}"#
        ));
        assert_eq!(parse_codex_limits(&line).unwrap(), expected, "{primary}");
    }
}

#[test]
fn codex_entry_of_rate_limits_by_id_wins_over_other_rate_limits() {
    let line = answer(&format!(
        r#"{{"rateLimits":{{"limitId":"other","primary":{},"secondary":null}},"rateLimitsByLimitId":{{"codex":{{"limitId":"codex","primary":{},"secondary":null}}}}}}"#,
        window_json(300, "90"),
        window_json(43200, "10"),
    ));
    assert_eq!(
        parse_codex_limits(&line).unwrap(),
        vec![window(LimitKind::Month, 10.0, 43200)]
    );
}

#[test]
fn rate_limits_of_another_limit_are_no_codex_limits() {
    let line = answer(&format!(
        r#"{{"rateLimits":{{"limitId":"other","primary":{},"secondary":null}}}}"#,
        window_json(300, "5"),
    ));
    assert_eq!(
        parse_codex_limits(&line).unwrap_err().to_string(),
        "invalid usage response: no codex limits"
    );
}

#[test]
fn unknown_window_duration_is_skipped() {
    let line = answer(&format!(
        r#"{{"rateLimits":{{"limitId":"codex","primary":{},"secondary":{}}}}}"#,
        window_json(60, "50"),
        window_json(10080, "20"),
    ));
    assert_eq!(
        parse_codex_limits(&line).unwrap(),
        vec![window(LimitKind::SevenDay, 20.0, 10080)]
    );
}

#[test]
fn error_member_becomes_the_error_message() {
    let line = r#"{"id":2,"error":{"code":-32000,"message":"not signed in"}}"#;
    assert_eq!(
        parse_codex_limits(line).unwrap_err().to_string(),
        "invalid usage response: not signed in"
    );
}

#[test]
fn text_that_is_not_json_is_an_error() {
    assert!(parse_codex_limits("codex: not signed in").is_err());
}

#[test]
fn only_the_answer_with_id_two_is_the_rate_limits_answer() {
    let rows = [
        (r#"{"id":2,"result":{}}"#, true),
        (r#"{"id":1,"result":{}}"#, false),
        (
            r#"{"method":"account/rateLimits/updated","params":{}}"#,
            false,
        ),
        ("garbage", false),
    ];
    for (line, expected) in rows {
        assert_eq!(is_rate_limits_answer(line), expected, "{line}");
    }
}

#[test]
fn requests_initialize_then_announce_then_ask_for_rate_limits() {
    let requests = CodexLimits::new("HOME", PathBuf::from("/codex")).requests();
    let parsed: Vec<Value> = requests
        .iter()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(parsed.len(), 3);
    assert_eq!(parsed[0]["id"], 1);
    assert_eq!(parsed[0]["method"], "initialize");
    assert!(parsed[1].get("id").is_none());
    assert_eq!(parsed[1]["method"], "initialized");
    assert_eq!(parsed[2]["id"], 2);
    assert_eq!(parsed[2]["method"], "account/rateLimits/read");
}

#[test]
fn the_codex_command_runs_app_server_inside_its_home() {
    let command = app_server_command(PathBuf::from("/bin/codex"), PathBuf::from("/work/.codex"));
    assert_eq!(command.program, PathBuf::from("/bin/codex"));
    assert_eq!(command.args, vec!["app-server"]);
    assert_eq!(
        command.env,
        vec![("CODEX_HOME".to_string(), "/work/.codex".into())]
    );
}
