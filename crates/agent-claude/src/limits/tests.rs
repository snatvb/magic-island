use super::*;

const RESETS_OK: &str = "2026-12-01T12:00:00+00:00";

fn utc(instant: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(instant)
        .unwrap()
        .with_timezone(&Utc)
}

fn window(kind: LimitKind, used_percent: f64, window_minutes: u32, resets_at: &str) -> LimitWindow {
    LimitWindow {
        kind,
        used_percent,
        window_minutes,
        resets_at: Some(utc(resets_at)),
    }
}

fn five_hour(used_percent: f64, resets_at: &str) -> LimitWindow {
    window(
        LimitKind::FiveHour,
        used_percent,
        LimitKind::FiveHour.minutes(),
        resets_at,
    )
}

fn seven_day(used_percent: f64, resets_at: &str) -> LimitWindow {
    window(
        LimitKind::SevenDay,
        used_percent,
        LimitKind::SevenDay.minutes(),
        resets_at,
    )
}

fn opus() -> LimitKind {
    LimitKind::SevenDayModel("opus".to_string())
}

fn control_line(kind: &str, subtype: &str, payload: &str) -> String {
    format!(r#"{{"type":"{kind}","response":{{"subtype":"{subtype}","response":{payload}}}}}"#)
}

fn rate_limits_line(body: &str) -> String {
    control_line(
        "control_response",
        "success",
        &format!(r#"{{"rate_limits":{body}}}"#),
    )
}

fn window_json(utilization: &str) -> String {
    format!(r#"{{"utilization":{utilization},"resets_at":"{RESETS_OK}"}}"#)
}

#[test]
fn parses_the_cli_answer() {
    let line = include_str!("../../tests/fixtures/get_usage.json");
    let windows = parse_claude_usage(line).unwrap();
    assert_eq!(
        windows,
        vec![
            five_hour(23.0, "2026-11-30T23:49:59.848929+00:00"),
            seven_day(18.5, "2026-12-06T00:59:59.848947+00:00"),
            window(
                LimitKind::SevenDayModel("fable".to_string()),
                0.0,
                LimitKind::SevenDay.minutes(),
                "2026-12-06T01:00:00+00:00",
            ),
        ]
    );
}

#[test]
fn rejects_text_that_is_not_json() {
    assert!(parse_claude_usage("not json").is_err());
}

#[test]
fn rejects_wrong_record_type() {
    let line = control_line(
        "assistant",
        "success",
        r#"{"rate_limits":{"five_hour":null}}"#,
    );
    assert!(parse_claude_usage(&line).is_err());
}

#[test]
fn rejects_missing_record_type() {
    let line =
        r#"{"response":{"subtype":"success","response":{"rate_limits":{"five_hour":null}}}}"#;
    assert!(parse_claude_usage(line).is_err());
}

#[test]
fn rejects_error_subtype() {
    let line = control_line(
        "control_response",
        "error",
        r#"{"rate_limits":{"five_hour":null}}"#,
    );
    assert!(parse_claude_usage(&line).is_err());
}

#[test]
fn rejects_answer_without_rate_limits() {
    let line = control_line(
        "control_response",
        "success",
        r#"{"subscription_type":"x"}"#,
    );
    assert!(parse_claude_usage(&line).is_err());
}

#[test]
fn empty_when_every_window_is_null() {
    let body = r#"{"five_hour":null,"seven_day":null,"seven_day_opus":null,"seven_day_sonnet":null,"model_scoped":null}"#;
    assert_eq!(parse_claude_usage(&rate_limits_line(body)).unwrap(), vec![]);
}

#[test]
fn clamps_utilization_to_the_range() {
    let body = format!(
        r#"{{"five_hour":{},"seven_day":{}}}"#,
        window_json("140"),
        window_json("-3")
    );
    let windows = parse_claude_usage(&rate_limits_line(&body)).unwrap();
    assert_eq!(
        windows,
        vec![five_hour(100.0, RESETS_OK), seven_day(0.0, RESETS_OK)]
    );
}

#[test]
fn keeps_one_opus_window_when_model_scoped_duplicates_it() {
    let body = format!(
        r#"{{"seven_day_opus":{},"model_scoped":[{{"display_name":"opus","utilization":99,"resets_at":"{RESETS_OK}"}}]}}"#,
        window_json("12")
    );
    let windows = parse_claude_usage(&rate_limits_line(&body)).unwrap();
    assert_eq!(
        windows,
        vec![window(
            opus(),
            12.0,
            LimitKind::SevenDay.minutes(),
            RESETS_OK
        )]
    );
}

#[test]
fn model_scoped_name_case_collapses_with_the_named_window() {
    let body = format!(
        r#"{{"seven_day_opus":{},"model_scoped":[{{"display_name":"Opus","utilization":99,"resets_at":"{RESETS_OK}"}}]}}"#,
        window_json("12")
    );
    let windows = parse_claude_usage(&rate_limits_line(&body)).unwrap();
    let opus_windows: Vec<&LimitWindow> = windows
        .iter()
        .filter(|window| window.kind == opus())
        .collect();
    assert_eq!(opus_windows.len(), 1);
    assert_eq!(opus_windows[0].used_percent, 12.0);
}

#[test]
fn parses_named_seven_day_sonnet() {
    let body = format!(r#"{{"seven_day_sonnet":{}}}"#, window_json("31"));
    let windows = parse_claude_usage(&rate_limits_line(&body)).unwrap();
    assert_eq!(
        windows,
        vec![window(
            LimitKind::SevenDayModel("sonnet".to_string()),
            31.0,
            LimitKind::SevenDay.minutes(),
            RESETS_OK,
        )]
    );
}

#[test]
fn a_window_without_a_reset_is_kept_while_it_reports_utilization() {
    let rows = [
        (r#"{"utilization":0,"resets_at":null}"#, true),
        (r#"{"utilization":0}"#, true),
        (r#"{"utilization":null,"resets_at":null}"#, false),
    ];
    for (five_hour_json, kept) in rows {
        let body = format!(
            r#"{{"five_hour":{five_hour_json},"seven_day":{}}}"#,
            window_json("10")
        );
        let windows = parse_claude_usage(&rate_limits_line(&body)).unwrap();
        let idle = LimitWindow {
            resets_at: None,
            ..five_hour(0.0, RESETS_OK)
        };
        let expected = if kept {
            vec![idle, seven_day(10.0, RESETS_OK)]
        } else {
            vec![seven_day(10.0, RESETS_OK)]
        };
        assert_eq!(windows, expected, "{five_hour_json}");
    }
}

#[test]
fn skips_window_with_unparsable_resets_at() {
    let body = format!(
        r#"{{"five_hour":{{"utilization":40,"resets_at":"soon"}},"seven_day":{}}}"#,
        window_json("10")
    );
    let windows = parse_claude_usage(&rate_limits_line(&body)).unwrap();
    assert_eq!(windows, vec![seven_day(10.0, RESETS_OK)]);
}

#[test]
fn orders_windows_by_kind() {
    let body = format!(
        r#"{{"model_scoped":[{{"display_name":"zeta","utilization":1,"resets_at":"{RESETS_OK}"}},{{"display_name":"alpha","utilization":2,"resets_at":"{RESETS_OK}"}}],"seven_day":{},"five_hour":{}}}"#,
        window_json("10"),
        window_json("20")
    );
    let kinds: Vec<LimitKind> = parse_claude_usage(&rate_limits_line(&body))
        .unwrap()
        .into_iter()
        .map(|window| window.kind)
        .collect();
    assert_eq!(
        kinds,
        vec![
            LimitKind::FiveHour,
            LimitKind::SevenDay,
            LimitKind::SevenDayModel("alpha".to_string()),
            LimitKind::SevenDayModel("zeta".to_string()),
        ]
    );
}

#[test]
fn the_fixture_line_is_a_control_response() {
    let line = include_str!("../../tests/fixtures/get_usage.json");
    assert!(is_control_response(line));
}

#[test]
fn spaces_inside_the_json_do_not_hide_a_control_response() {
    assert!(is_control_response(
        r#"{"type": "control_response", "response": {}}"#
    ));
}

#[test]
fn a_control_response_type_only_nested_deeper_is_not_a_control_response() {
    assert!(!is_control_response(
        r#"{"type":"assistant","x":{"type":"control_response"}}"#
    ));
}

#[test]
fn a_control_request_is_not_a_control_response() {
    assert!(!is_control_response(r#"{"type":"control_request"}"#));
}

#[test]
fn lines_that_are_not_objects_with_a_string_type_are_rejected() {
    assert!(!is_control_response("not json"));
    assert!(!is_control_response(""));
    assert!(!is_control_response("[]"));
    assert!(!is_control_response(r#"{"type":5}"#));
}

#[test]
fn the_usage_request_asks_for_get_usage() {
    assert_eq!(
        USAGE_REQUEST,
        r#"{"type":"control_request","request_id":"u1","request":{"subtype":"get_usage"}}"#
    );
}

#[test]
fn the_claude_command_carries_the_usage_flags() {
    let command = usage_command(
        PathBuf::from("C:\\bin\\claude.exe"),
        PathBuf::from("D:\\tmp"),
    );
    assert_eq!(command.program, PathBuf::from("C:\\bin\\claude.exe"));
    assert_eq!(command.working_dir, PathBuf::from("D:\\tmp"));
    assert!(command.env.is_empty());
    assert_eq!(
        command.args,
        vec![
            "--print",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--no-session-persistence",
            "--tools",
            "",
        ]
    );
}

#[test]
fn the_fixture_parses_to_these_windows() {
    let line = include_str!("../../tests/fixtures/get_usage.json");
    assert_eq!(
        parse_claude_usage(line).expect("the fixture parses"),
        vec![
            LimitWindow {
                kind: LimitKind::FiveHour,
                used_percent: 23.0,
                window_minutes: 300,
                resets_at: Some(utc("2026-11-30T23:49:59.848929+00:00")),
            },
            LimitWindow {
                kind: LimitKind::SevenDay,
                used_percent: 18.5,
                window_minutes: 10080,
                resets_at: Some(utc("2026-12-06T00:59:59.848947+00:00")),
            },
            LimitWindow {
                kind: LimitKind::SevenDayModel("fable".to_string()),
                used_percent: 0.0,
                window_minutes: 10080,
                resets_at: Some(utc("2026-12-06T01:00:00+00:00")),
            },
        ]
    );
}
