use super::*;

use magic_island_agent_claude::parse_claude_usage;

#[test]
fn only_an_explicit_fetch_spins_the_ring() {
    assert!(!FetchState::Idle.spins_ring());
    assert!(!FetchState::Pending(FetchTrigger::Background).spins_ring());
    assert!(FetchState::Pending(FetchTrigger::Explicit).spins_ring());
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
