use std::fs;
use std::sync::Arc;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use magic_island_agent_claude::{ClaudeLimits, USAGE_REQUEST, parse_claude_usage};
use magic_island_domain::agent::{LimitsProbe, ProbeCommand};
use magic_island_domain::limits::{LimitWindow, LimitsError};
use magic_island_domain::session::Provider;
use magic_island_limit_fetch::*;
use magic_island_protocol::DataEvent;

mod fake_cli;
mod fake_file;
mod fetch;
mod keyed;
mod threads;

const ANSWER: &str = include_str!("../../../agent-claude/tests/fixtures/get_usage.json");
const FAKE_EXIT_POLL: Duration = Duration::from_millis(5);

fn fake_timings() -> FetchTimings {
    FetchTimings {
        exit_poll: FAKE_EXIT_POLL,
        ..FetchTimings::default()
    }
}

fn fixture_windows() -> Vec<LimitWindow> {
    parse_claude_usage(ANSWER).expect("the fixture parses")
}

struct FakeProbe {
    locate: Box<dyn Fn() -> Option<ProbeCommand> + Send + Sync>,
    explain: fn(&str) -> Option<String>,
    claude: ClaudeLimits,
}

impl FakeProbe {
    fn new(locate: impl Fn() -> Option<ProbeCommand> + Send + Sync + 'static) -> FakeProbe {
        FakeProbe {
            locate: Box::new(locate),
            explain: |_| None,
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

    fn explain(&self, stderr: &str) -> Option<String> {
        (self.explain)(stderr)
    }
}

fn source(
    provider: Provider,
    locate: impl Fn() -> Option<ProbeCommand> + Send + Sync + 'static,
) -> LimitsSource {
    LimitsSource {
        provider,
        probe: Arc::new(FakeProbe::new(locate)),
        keyed: None,
    }
}

fn fetch_claude(
    command: &ProbeCommand,
    timings: FetchTimings,
) -> Result<Vec<LimitWindow>, FetchError> {
    let probe: Arc<dyn LimitsProbe> = Arc::new(ClaudeLimits::new("HOME"));
    fetch_usage(&probe, command, timings)
}
