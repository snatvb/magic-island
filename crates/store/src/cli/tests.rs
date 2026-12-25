use super::*;

fn parse_strs(arguments: &[&str]) -> Result<Options, String> {
    parse(arguments.iter().map(|argument| argument.to_string()))
}

fn utc(instant: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(instant)
        .expect("valid timestamp")
        .with_timezone(&Utc)
}

#[test]
fn no_arguments_run_forever() {
    assert_eq!(parse_strs(&[]), Ok(Options::default()));
}

#[test]
fn exit_after_takes_seconds() {
    let options = parse_strs(&["--exit-after", "5"]).unwrap();
    assert_eq!(options.exit_after, Some(Duration::from_secs(5)));
}

#[test]
fn exit_after_without_value_fails() {
    assert!(parse_strs(&["--exit-after"]).is_err());
}

#[test]
fn unknown_argument_fails() {
    assert!(parse_strs(&["--frobnicate"]).is_err());
}

#[test]
fn logs_dir_takes_a_path() {
    let options = parse_strs(&["--logs-dir", "D:\\logs"]).unwrap();
    assert_eq!(options.logs_dir, Some(PathBuf::from("D:\\logs")));
}

#[test]
fn render_marketing_takes_a_directory() {
    let options = parse_strs(&["--render-marketing", "D:\\marketing"]).unwrap();
    assert_eq!(
        options.render_marketing,
        Some(PathBuf::from("D:\\marketing"))
    );
}

#[test]
fn render_marketing_without_value_fails() {
    assert!(parse_strs(&["--render-marketing"]).is_err());
}

#[test]
fn ledger_takes_a_path() {
    let options = parse_strs(&["--ledger", "D:\\days.json"]).unwrap();
    assert_eq!(options.ledger, Some(PathBuf::from("D:\\days.json")));
}

#[test]
fn ledger_without_value_fails() {
    assert!(parse_strs(&["--ledger"]).is_err());
}

#[test]
fn log_file_takes_a_path() {
    let options = parse_strs(&["--log-file", "D:\\run.log"]).unwrap();
    assert_eq!(options.log_file, Some(PathBuf::from("D:\\run.log")));
}

#[test]
fn log_file_without_value_fails() {
    let error = parse_strs(&["--log-file"]).unwrap_err();
    assert_eq!(error, "--log-file needs a path");
}

#[test]
fn logs_dir_without_value_fails() {
    assert!(parse_strs(&["--logs-dir"]).is_err());
}

#[test]
fn settings_takes_a_path() {
    let options = parse_strs(&["--settings", "D:\\s.toml"]).unwrap();
    assert_eq!(options.settings, Some(PathBuf::from("D:\\s.toml")));
}

#[test]
fn settings_without_value_fails() {
    assert!(parse_strs(&["--settings"]).is_err());
}

#[test]
fn now_takes_an_rfc_3339_timestamp() {
    let options = parse_strs(&["--now", "2026-11-25T06:20:00Z"]).unwrap();
    assert_eq!(options.now, Some(utc("2026-11-25T06:20:00Z")));
}

#[test]
fn now_with_an_offset_is_stored_in_utc() {
    let options = parse_strs(&["--now", "2026-11-25T09:20:00+03:00"]).unwrap();
    assert_eq!(options.now, Some(utc("2026-11-25T06:20:00Z")));
}

#[test]
fn now_with_an_unparsable_value_fails_naming_the_flag() {
    let error = parse_strs(&["--now", "yesterday"]).unwrap_err();
    assert!(error.contains("--now"), "{error}");
}

#[test]
fn now_without_value_fails() {
    assert!(parse_strs(&["--now"]).is_err());
}

#[test]
fn dump_snapshot_is_a_valueless_flag() {
    let options = parse_strs(&["--dump-snapshot"]).unwrap();
    assert!(options.dump_snapshot);
    assert_eq!(
        Options {
            dump_snapshot: true,
            ..Options::default()
        },
        options
    );
}

#[test]
fn every_flag_in_one_run() {
    let options = parse_strs(&[
        "--dump-snapshot",
        "--now",
        "2026-11-25T06:20:00Z",
        "--exit-after",
        "3",
        "--logs-dir",
        "D:\\l",
        "--settings",
        "D:\\s.toml",
        "--opencode-db",
        "D:\\oc.db",
        "--t3-db",
        "D:\\t3.sqlite",
    ])
    .unwrap();
    assert_eq!(
        options,
        Options {
            exit_after: Some(Duration::from_secs(3)),
            logs_dir: Some(PathBuf::from("D:\\l")),
            settings: Some(PathBuf::from("D:\\s.toml")),
            now: Some(utc("2026-11-25T06:20:00Z")),
            dump_snapshot: true,
            no_limits: false,
            fake_limits: None,
            expanded: false,
            demo_width: false,
            demo_notice: false,
            no_tray: false,
            opencode_db: Some(PathBuf::from("D:\\oc.db")),
            codex_home: None,
            agy: None,
            grok: None,
            grok_home: None,
            gemini_home: None,
            t3_db: Some(PathBuf::from("D:\\t3.sqlite")),
            ledger: None,
            log_file: None,
            render_marketing: None,
            headless: false,
            finish_update: None,
        }
    );
}

#[test]
fn t3_db_takes_a_path() {
    let options = parse_strs(&["--t3-db", "D:\\t3.sqlite"]).unwrap();
    assert_eq!(options.t3_db, Some(PathBuf::from("D:\\t3.sqlite")));
}

#[test]
fn t3_db_without_value_fails_naming_the_flag() {
    let error = parse_strs(&["--t3-db"]).unwrap_err();
    assert!(error.contains("--t3-db"), "{error}");
}

#[test]
fn opencode_db_takes_a_path() {
    let options = parse_strs(&["--opencode-db", "D:\\oc.db"]).unwrap();
    assert_eq!(options.opencode_db, Some(PathBuf::from("D:\\oc.db")));
}

#[test]
fn codex_home_takes_a_path() {
    let options = parse_strs(&["--codex-home", "D:\\codex"]).unwrap();
    assert_eq!(options.codex_home, Some(PathBuf::from("D:\\codex")));
}

#[test]
fn codex_home_without_value_fails_naming_the_flag() {
    let error = parse_strs(&["--codex-home"]).unwrap_err();
    assert!(error.contains("--codex-home"), "{error}");
}

#[test]
fn grok_home_takes_a_path() {
    let options = parse_strs(&["--grok-home", "D:\\grok"]).unwrap();
    assert_eq!(options.grok_home, Some(PathBuf::from("D:\\grok")));
}

#[test]
fn grok_home_without_value_fails_naming_the_flag() {
    let error = parse_strs(&["--grok-home"]).unwrap_err();
    assert!(error.contains("--grok-home"), "{error}");
}

#[test]
fn gemini_home_takes_a_path() {
    let options = parse_strs(&["--gemini-home", "D:\\gemini"]).unwrap();
    assert_eq!(options.gemini_home, Some(PathBuf::from("D:\\gemini")));
}

#[test]
fn agy_takes_a_path() {
    let options = parse_strs(&["--agy", "D:\\agy.exe"]).unwrap();
    assert_eq!(options.agy, Some(PathBuf::from("D:\\agy.exe")));
}

#[test]
fn agy_without_value_fails_naming_the_flag() {
    let error = parse_strs(&["--agy"]).unwrap_err();
    assert!(error.contains("--agy"), "{error}");
}

#[test]
fn grok_takes_a_path() {
    let options = parse_strs(&["--grok", "D:\\grok.exe"]).unwrap();
    assert_eq!(options.grok, Some(PathBuf::from("D:\\grok.exe")));
}

#[test]
fn grok_without_value_fails_naming_the_flag() {
    let error = parse_strs(&["--grok"]).unwrap_err();
    assert!(error.contains("--grok"), "{error}");
}

#[test]
fn opencode_db_without_value_fails_naming_the_flag() {
    let error = parse_strs(&["--opencode-db"]).unwrap_err();
    assert!(error.contains("--opencode-db"), "{error}");
}

#[test]
fn no_limits_is_a_valueless_flag() {
    let options = parse_strs(&["--no-limits"]).unwrap();
    assert!(options.no_limits);
    assert_eq!(options.fake_limits, None);
}

#[test]
fn fake_limits_takes_a_path() {
    let options = parse_strs(&["--fake-limits", "D:\\u.json"]).unwrap();
    assert!(!options.no_limits);
    assert_eq!(options.fake_limits, Some(PathBuf::from("D:\\u.json")));
}

#[test]
fn fake_limits_without_value_fails() {
    assert!(parse_strs(&["--fake-limits"]).is_err());
}

#[test]
fn no_limits_with_fake_limits_fails_naming_both_flags() {
    let error = parse_strs(&["--no-limits", "--fake-limits", "D:\\u.json"]).unwrap_err();
    assert!(error.contains("--no-limits"), "{error}");
    assert!(error.contains("--fake-limits"), "{error}");
}

#[test]
fn valueless_flags_set_only_their_option() {
    let cases = [
        (
            "--demo-width",
            Options {
                demo_width: true,
                ..Options::default()
            },
        ),
        (
            "--demo-notice",
            Options {
                demo_notice: true,
                ..Options::default()
            },
        ),
        (
            "--expanded",
            Options {
                expanded: true,
                ..Options::default()
            },
        ),
        (
            "--no-tray",
            Options {
                no_tray: true,
                ..Options::default()
            },
        ),
        (
            "--headless",
            Options {
                headless: true,
                ..Options::default()
            },
        ),
    ];
    for (flag, expected) in cases {
        assert_eq!(parse_strs(&[flag]), Ok(expected), "{flag}");
    }
}

#[test]
fn finish_update_takes_a_process_and_a_version() {
    let options = parse_strs(&["--finish-update", "4242", "0.14.1"]).unwrap();
    let expected = FinishUpdate {
        old_app: 4242,
        version: "0.14.1".to_string(),
    };
    assert_eq!(options.finish_update, Some(expected));
    let broken: [&[&str]; 4] = [
        &["--finish-update"],
        &["--finish-update", "4242"],
        &["--finish-update", "island", "0.14.1"],
        &["--finish-update", "-1", "0.14.1"],
    ];
    for arguments in broken {
        let error = parse_strs(arguments).unwrap_err();
        assert!(error.starts_with("--finish-update"), "{error}");
    }
}
