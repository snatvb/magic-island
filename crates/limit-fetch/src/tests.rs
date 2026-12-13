use super::*;

use magic_island_agent_claude::parse_claude_usage;

#[test]
fn the_refresh_interval_is_five_minutes() {
    assert_eq!(REFRESH_EVERY, Duration::from_secs(300));
}

#[test]
fn only_an_explicit_fetch_spins_the_ring() {
    assert!(!FetchState::Idle.spins_ring());
    assert!(!FetchState::Pending(FetchTrigger::Background).spins_ring());
    assert!(FetchState::Pending(FetchTrigger::Explicit).spins_ring());
}

#[test]
fn the_default_timings_are_thirty_seconds_and_five() {
    let timings = FetchTimings::default();
    assert_eq!(timings.response, Duration::from_secs(30));
    assert_eq!(timings.exit_grace, Duration::from_secs(5));
}

#[test]
fn every_error_text_is_the_promised_one() {
    assert_eq!(
        FetchError::NotFound(format!("claude{}", std::env::consts::EXE_SUFFIX)).to_string(),
        format!("claude{} not found", std::env::consts::EXE_SUFFIX)
    );
    assert_eq!(
        FetchError::Spawn("claude".to_string(), io::Error::other("boom")).to_string(),
        "cannot start claude: boom"
    );
    assert_eq!(
        FetchError::NoResponse("claude".to_string()).to_string(),
        "claude exited without a usage answer"
    );
    assert_eq!(
        FetchError::Timeout("claude".to_string()).to_string(),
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
