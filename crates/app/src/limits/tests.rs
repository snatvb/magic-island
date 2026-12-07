use super::*;
use std::fs;

use fake_cli::TempDir;
use magic_island_agent_claude::{ClaudeLimits, USAGE_REQUEST, parse_claude_usage};

mod fake_cli;
mod fetch;
mod threads;

const ANSWER: &str = include_str!("../../../agent-claude/tests/fixtures/get_usage.json");

fn fixture_windows() -> Vec<LimitWindow> {
    parse_claude_usage(ANSWER).expect("the fixture parses")
}

struct FakeProbe {
    locate: Box<dyn Fn() -> Option<ProbeCommand> + Send + Sync>,
    claude: ClaudeLimits,
}

impl FakeProbe {
    fn new(locate: impl Fn() -> Option<ProbeCommand> + Send + Sync + 'static) -> FakeProbe {
        FakeProbe {
            locate: Box::new(locate),
            claude: ClaudeLimits::new("HOME"),
        }
    }
}

impl LimitsProbe for FakeProbe {
    fn name(&self) -> &str {
        self.claude.name()
    }

    fn command(&self) -> Option<ProbeCommand> {
        (self.locate)()
    }

    fn requests(&self) -> Vec<String> {
        self.claude.requests()
    }

    fn is_answer(&self, line: &str) -> bool {
        self.claude.is_answer(line)
    }

    fn parse(&self, line: &str) -> Result<Vec<LimitWindow>, LimitsError> {
        self.claude.parse(line)
    }
}

fn source(
    provider: Provider,
    locate: impl Fn() -> Option<ProbeCommand> + Send + Sync + 'static,
) -> LimitsSource {
    LimitsSource {
        provider,
        probe: Arc::new(FakeProbe::new(locate)),
    }
}

fn fetch_claude(
    command: &ProbeCommand,
    timings: FetchTimings,
) -> Result<Vec<LimitWindow>, FetchError> {
    let probe: Arc<dyn LimitsProbe> = Arc::new(ClaudeLimits::new("HOME"));
    fetch_usage(&probe, command, timings)
}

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

#[test]
fn read_fake_limits_parses_the_fixture_file() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../agent-claude/tests/fixtures/get_usage.json");

    let windows = read_fake_limits(&path, &ClaudeLimits::new("HOME")).expect("the fixture reads");

    assert_eq!(windows, fixture_windows());
}

#[test]
fn read_fake_limits_names_a_missing_file() {
    let dir = TempDir::new("fake-missing");
    let path = dir.path.join("absent.json");

    let error =
        read_fake_limits(&path, &ClaudeLimits::new("HOME")).expect_err("the file does not exist");

    assert!(error.contains(&path.display().to_string()), "{error}");
}

#[test]
fn read_fake_limits_names_an_unparsable_file() {
    let dir = TempDir::new("fake-bad");
    let path = dir.path.join("usage.json");
    fs::write(&path, "not json").unwrap();

    let error =
        read_fake_limits(&path, &ClaudeLimits::new("HOME")).expect_err("not json does not parse");

    assert!(error.contains(&path.display().to_string()), "{error}");
}
