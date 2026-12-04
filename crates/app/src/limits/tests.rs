use super::*;
use std::fs;

use fake_cli::TempDir;

mod fake_cli;
mod fetch;
mod find;
mod threads;

const ANSWER: &str = include_str!("../../../core/tests/fixtures/claude/get_usage.json");

fn fixture_windows() -> Vec<LimitWindow> {
    parse_claude_usage(ANSWER).expect("the fixture parses")
}

#[test]
fn the_refresh_interval_is_five_minutes() {
    assert_eq!(REFRESH_EVERY, Duration::from_secs(300));
}

#[test]
fn the_usage_request_asks_for_get_usage() {
    assert_eq!(
        USAGE_REQUEST,
        r#"{"type":"control_request","request_id":"u1","request":{"subtype":"get_usage"}}"#
    );
}

#[test]
fn the_default_timings_are_thirty_seconds_and_five() {
    let timings = FetchTimings::default();
    assert_eq!(timings.response, Duration::from_secs(30));
    assert_eq!(timings.exit_grace, Duration::from_secs(5));
}

#[test]
fn the_claude_command_carries_the_usage_flags() {
    let command = UsageCommand::claude(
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
fn every_error_text_is_the_promised_one() {
    assert_eq!(
        FetchError::NotFound.to_string(),
        format!("claude{} not found", std::env::consts::EXE_SUFFIX)
    );
    assert_eq!(
        FetchError::Spawn(io::Error::other("boom")).to_string(),
        "cannot start claude: boom"
    );
    assert_eq!(
        FetchError::NoResponse.to_string(),
        "claude exited without a usage answer"
    );
    assert_eq!(
        FetchError::Timeout.to_string(),
        "claude gave no usage answer in time"
    );
    let parse_error = parse_claude_usage("not json").expect_err("not json fails to parse");
    let parser_text = parse_error.to_string();
    assert_eq!(FetchError::Invalid(parse_error).to_string(), parser_text);
}

#[test]
fn an_unparsable_answer_is_reported_without_the_answer_text() {
    let line = r#"{"type":"control_response","response":{"subtype":"success","response":{"secret":"s3cr3t"}}}"#;
    let error =
        FetchError::Invalid(parse_claude_usage(line).expect_err("the answer has no rate_limits"));

    let text = error.to_string();

    assert!(text.contains("no rate_limits"), "{text}");
    assert!(!text.contains("s3cr3t"), "{text}");
}

#[test]
fn read_fake_limits_parses_the_fixture_file() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/tests/fixtures/claude/get_usage.json");

    let windows = read_fake_limits(&path).expect("the fixture reads");

    assert_eq!(windows, fixture_windows());
}

#[test]
fn read_fake_limits_names_a_missing_file() {
    let dir = TempDir::new("fake-missing");
    let path = dir.path.join("absent.json");

    let error = read_fake_limits(&path).expect_err("the file does not exist");

    assert!(error.contains(&path.display().to_string()), "{error}");
}

#[test]
fn read_fake_limits_names_an_unparsable_file() {
    let dir = TempDir::new("fake-bad");
    let path = dir.path.join("usage.json");
    fs::write(&path, "not json").unwrap();

    let error = read_fake_limits(&path).expect_err("not json does not parse");

    assert!(error.contains(&path.display().to_string()), "{error}");
}
