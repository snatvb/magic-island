use std::collections::BTreeSet;
use std::time::Duration;

use magic_island_domain::agent::{LimitsProbe, ProbeCommand};
use magic_island_domain::limits::{LimitWindow, LimitsError};
use magic_island_domain::session::Provider;
use magic_island_settings::AgentSwitches;

use super::*;

const PATIENCE: Duration = Duration::from_secs(20);

enum Step {
    Views(&'static str),
    Leaves(&'static str),
    EverybodyLeaves,
    RoundStarts,
}

type Steps = &'static [(u64, Step, bool)];

use Step::{EverybodyLeaves, Leaves, RoundStarts, Views};

#[test]
fn limits_are_asked_only_for_a_machine_that_sent_its_view() {
    let cases: [(&str, Steps); 8] = [
        ("nobody is linked", &[(0, RoundStarts, false)]),
        (
            "the first link asks at once, the second waits for the round",
            &[
                (0, RoundStarts, false),
                (60, Views("mac"), true),
                (60, RoundStarts, true),
                (90, Views("pc"), false),
                (360, RoundStarts, true),
            ],
        ),
        (
            "limits go on until the last machine leaves",
            &[
                (0, Views("mac"), true),
                (0, Views("pc"), false),
                (0, RoundStarts, true),
                (60, Leaves("mac"), false),
                (300, RoundStarts, true),
                (360, Leaves("pc"), false),
                (600, RoundStarts, false),
            ],
        ),
        (
            "a restart of the links leaves nobody to ask for until one is back",
            &[
                (0, Views("mac"), true),
                (0, Views("pc"), false),
                (0, RoundStarts, true),
                (60, EverybodyLeaves, false),
                (300, RoundStarts, false),
                (360, Views("mac"), true),
                (360, RoundStarts, true),
            ],
        ),
        (
            "a link after 1 minute does not ask again",
            &[
                (0, Views("mac"), true),
                (0, RoundStarts, true),
                (10, Leaves("mac"), false),
                (60, Views("mac"), false),
                (300, RoundStarts, true),
            ],
        ),
        (
            "a link after 6 minutes asks at once, the idle round did not count",
            &[
                (0, Views("mac"), true),
                (0, RoundStarts, true),
                (10, Leaves("mac"), false),
                (300, RoundStarts, false),
                (360, Views("mac"), true),
                (360, RoundStarts, true),
            ],
        ),
        (
            "exactly 5 minutes is not recent",
            &[
                (0, Views("mac"), true),
                (0, RoundStarts, true),
                (10, Leaves("mac"), false),
                (299, Views("mac"), false),
                (299, Leaves("mac"), false),
                (300, Views("mac"), true),
            ],
        ),
        (
            "another letter case is the same machine",
            &[
                (0, Views("mac"), true),
                (0, Views("MAC"), false),
                (0, RoundStarts, true),
                (10, Leaves("Mac"), false),
                (300, RoundStarts, false),
            ],
        ),
    ];
    let start = Instant::now();
    for (case, steps) in cases {
        let mut demand = Demand::default();
        for (index, (second, step, asks)) in steps.iter().enumerate() {
            let now = start + Duration::from_secs(*second);
            let asked = match step {
                Views(peer) => demand.viewed(peer, now),
                Leaves(peer) => {
                    demand.left(peer);
                    false
                }
                EverybodyLeaves => {
                    demand.everybody_left();
                    false
                }
                RoundStarts => {
                    demand.round_starts(now);
                    demand.round_fetches
                }
            };
            assert_eq!(asked, *asks, "{case}, step {index}");
        }
    }
}

struct CountedProbe(Sender<()>);

impl LimitsProbe for CountedProbe {
    fn name(&self) -> &str {
        "counted"
    }

    fn command(&self) -> Option<ProbeCommand> {
        let _ = self.0.send(());
        None
    }

    fn requests(&self) -> Vec<String> {
        Vec::new()
    }

    fn is_answer(&self, _line: &str) -> bool {
        false
    }

    fn parse(&self, _line: &str) -> Result<Vec<LimitWindow>, LimitsError> {
        Ok(Vec::new())
    }
}

fn counted_source(provider: Provider) -> (LimitsSource, Receiver<()>) {
    let (asked, asks) = mpsc::channel();
    let source = LimitsSource {
        provider,
        probe: Arc::new(CountedProbe(asked)),
        keyed: None,
    };
    (source, asks)
}

#[test]
fn the_first_view_wakes_the_thread_and_an_agent_switched_off_is_never_asked() {
    let settings = Settings {
        agents: AgentSwitches {
            limits_off: BTreeSet::from([Provider::Codex.key().to_string()]),
            ..AgentSwitches::default()
        },
        ..Settings::default()
    };
    let switches = SpeedWindowSwitches::from_settings(&settings);
    let (gate, woken) = LimitsGate::new();
    let (data_events, engine) = mpsc::channel();
    let (claude, claude_asks) = counted_source(Provider::Claude);
    let (codex, codex_asks) = counted_source(Provider::Codex);
    let round_ended = || {
        for _ in 0..2 {
            engine.recv_timeout(PATIENCE).expect("a round ends");
        }
    };

    fetch_on_demand(vec![claude, codex], &gate, woken, switches, data_events).unwrap();
    round_ended();
    assert_eq!(claude_asks.try_iter().count(), 0, "nobody is linked");

    gate.viewed("mac", Instant::now());
    round_ended();
    assert_eq!(claude_asks.try_iter().count(), 1);
    assert_eq!(codex_asks.try_iter().count(), 0, "switched off");
}

#[test]
fn no_limits_starts_no_thread() {
    let options = Options {
        no_limits: true,
        ..Options::default()
    };
    let (data_events, engine) = mpsc::channel();
    let switches = SpeedWindowSwitches::default();
    start(&options, &Settings::default(), switches, &data_events).unwrap();
    drop(data_events);
    assert!(engine.recv().is_err(), "nothing is left that could send");
}
