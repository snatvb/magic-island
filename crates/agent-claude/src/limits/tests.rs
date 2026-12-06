use super::*;
use std::env;
#[cfg(unix)]
use std::fs;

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
        resets_at: utc(resets_at),
    }
}

fn five_hour(used_percent: f64, resets_at: &str) -> LimitWindow {
    window(
        LimitKind::FiveHour,
        used_percent,
        FIVE_HOUR_MINUTES,
        resets_at,
    )
}

fn seven_day(used_percent: f64, resets_at: &str) -> LimitWindow {
    window(
        LimitKind::SevenDay,
        used_percent,
        SEVEN_DAY_MINUTES,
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
                SEVEN_DAY_MINUTES,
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
        vec![window(opus(), 12.0, SEVEN_DAY_MINUTES, RESETS_OK)]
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
            SEVEN_DAY_MINUTES,
            RESETS_OK,
        )]
    );
}

#[test]
fn skips_window_without_resets_at() {
    let body = format!(
        r#"{{"five_hour":{{"utilization":40}},"seven_day":{}}}"#,
        window_json("10")
    );
    let windows = parse_claude_usage(&rate_limits_line(&body)).unwrap();
    assert_eq!(windows, vec![seven_day(10.0, RESETS_OK)]);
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

const ROOT: &str = if cfg!(windows) { "C:\\" } else { "/" };

fn dir(name: &str) -> PathBuf {
    PathBuf::from(ROOT).join(name)
}

fn binary() -> String {
    format!("claude{}", env::consts::EXE_SUFFIX)
}

fn path_var(entries: &[PathBuf]) -> Option<OsString> {
    Some(env::join_paths(entries).expect("the entries join"))
}

fn exists_in(paths: Vec<PathBuf>) -> impl Fn(&Path) -> bool {
    move |path| paths.iter().any(|known| known == path)
}

#[test]
fn find_uses_a_path_directory_holding_claude() {
    assert_eq!(
        find_claude(
            path_var(&[dir("a"), dir("b")]),
            None,
            exists_in(vec![dir("b").join(binary())]),
        ),
        Some(dir("b").join(binary()))
    );
}

#[test]
fn find_takes_the_earliest_path_directory() {
    assert_eq!(
        find_claude(
            path_var(&[dir("a"), dir("b")]),
            None,
            exists_in(vec![dir("a").join(binary()), dir("b").join(binary())]),
        ),
        Some(dir("a").join(binary()))
    );
}

#[test]
fn find_skips_empty_path_entries() {
    assert_eq!(
        find_claude(
            path_var(&[PathBuf::new(), PathBuf::new(), dir("b")]),
            None,
            exists_in(vec![dir("b").join(binary())]),
        ),
        Some(dir("b").join(binary()))
    );
}

#[test]
fn find_falls_back_to_the_user_profile() {
    let profile = dir("users").join("u");
    assert_eq!(
        find_claude(
            path_var(&[dir("a")]),
            Some(profile.clone().into_os_string()),
            exists_in(vec![profile.join(".local").join("bin").join(binary())]),
        ),
        Some(profile.join(".local").join("bin").join(binary()))
    );
}

#[test]
fn find_prefers_path_over_the_user_profile() {
    let profile = dir("users").join("u");
    assert_eq!(
        find_claude(
            path_var(&[dir("a")]),
            Some(profile.clone().into_os_string()),
            exists_in(vec![
                dir("a").join(binary()),
                profile.join(".local").join("bin").join(binary()),
            ]),
        ),
        Some(dir("a").join(binary()))
    );
}

#[test]
fn find_ignores_a_cmd_shim() {
    assert_eq!(
        find_claude(
            path_var(&[dir("a")]),
            Some(dir("users").join("u").into_os_string()),
            exists_in(vec![dir("a").join("claude.cmd")]),
        ),
        None
    );
}

#[test]
fn find_without_environment_gives_nothing() {
    assert_eq!(
        find_claude(None, Some(OsString::new()), exists_in(Vec::new())),
        None
    );
    assert_eq!(find_claude(None, None, exists_in(Vec::new())), None);
    assert_eq!(
        find_claude(Some(OsString::new()), None, exists_in(Vec::new())),
        None
    );
}

#[cfg(unix)]
#[test]
fn find_accepts_a_symlink_to_the_binary() {
    let temp = TempDir::new("symlink");
    let real = temp.path.join("claude-2.1.0");
    fs::write(&real, "").unwrap();
    let bin = temp.path.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let link = bin.join(binary());
    std::os::unix::fs::symlink(&real, &link).unwrap();

    assert_eq!(
        find_claude(Some(bin.into_os_string()), None, |path| path.is_file()),
        Some(link)
    );
}

#[cfg(unix)]
struct TempDir {
    path: std::path::PathBuf,
}

#[cfg(unix)]
impl TempDir {
    fn new(name: &str) -> TempDir {
        let path = env::temp_dir().join(format!(
            "magic-island-claude-limits-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        TempDir { path }
    }
}

#[cfg(unix)]
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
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
                resets_at: utc("2026-11-30T23:49:59.848929+00:00"),
            },
            LimitWindow {
                kind: LimitKind::SevenDay,
                used_percent: 18.5,
                window_minutes: 10080,
                resets_at: utc("2026-12-06T00:59:59.848947+00:00"),
            },
            LimitWindow {
                kind: LimitKind::SevenDayModel("fable".to_string()),
                used_percent: 0.0,
                window_minutes: 10080,
                resets_at: utc("2026-12-06T01:00:00+00:00"),
            },
        ]
    );
}
