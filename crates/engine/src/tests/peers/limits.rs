use super::*;

use magic_island_domain::limits::{LimitKind, LimitWindow};
use magic_island_island::MachineLimits;

fn week_used(used_percent: f64) -> LimitWindow {
    LimitWindow {
        kind: LimitKind::SevenDay,
        used_percent,
        window_minutes: LimitKind::SevenDay.minutes(),
        resets_at: Some(utc("2026-12-08T12:00:00Z")),
    }
}

fn reading(provider: Provider, windows: &[LimitWindow], problem: Option<&str>) -> DataEvent {
    DataEvent::Limits {
        provider,
        windows: windows.to_vec(),
        problem: problem.map(str::to_string),
    }
}

fn claude_read(used_percent: f64) -> DataEvent {
    reading(Provider::Claude, &[week_used(used_percent)], None)
}

fn claude_told(used_percent: f64) -> Vec<MachineLimits> {
    vec![MachineLimits {
        provider: Provider::Claude,
        windows: vec![week_used(used_percent)],
    }]
}

fn told(heard: &[Heard]) -> Vec<(&str, &[MachineLimits])> {
    heard
        .iter()
        .filter_map(|one| match one {
            Heard::Limits(peer, limits) => Some((peer.as_str(), limits.as_slice())),
            _ => None,
        })
        .collect()
}

fn started(name: &str) -> Served {
    Served::started(finished_logs(name), &on_period(Period::Today))
}

#[test]
fn a_peer_that_asked_gets_the_limits_before_its_state() {
    let served = started("limits-join");
    served.batch([claude_read(40.0)]);

    let heard = served.batch([joins("mac", &on_period(Period::Days7))]);

    assert!(
        matches!(
            &heard[..],
            [Heard::Limits(to, limits), Heard::State(..)]
                if to == "mac" && *limits == claude_told(40.0)
        ),
        "{heard:?}"
    );
    served.stop();
}

#[test]
fn an_agent_without_windows_or_with_its_limits_switched_off_here_is_not_told() {
    let mut own = on_period(Period::Today);
    own.agents.toggle_limits(Provider::Codex.key());
    let served = Served::started(finished_logs("limits-shown"), &own);
    served.batch([
        claude_read(40.0),
        reading(Provider::Codex, &[week_used(10.0)], None),
        reading(Provider::Grok, &[], Some("cannot read C:/Users/me")),
    ]);

    let mut all_agents = on_period(Period::Today);
    all_agents.agents.toggle_limits(Provider::Claude.key());
    let heard = served.batch([joins("mac", &all_agents)]);
    assert_eq!(told(&heard), [("mac", &claude_told(40.0)[..])]);

    served.own.set_agents(AgentSwitches::default());
    let heard = served.batch([DataEvent::ViewChanged]);
    let agents: Vec<Provider> = told(&heard)[0]
        .1
        .iter()
        .map(|limits| limits.provider)
        .collect();
    assert_eq!(agents, [Provider::Claude, Provider::Codex]);
    served.stop();
}

#[test]
fn limits_are_told_again_only_when_they_changed() {
    let served = started("limits-again");
    served.batch([claude_read(40.0)]);
    served.batch([joins("mac", &on_period(Period::Today))]);

    let same = served.batch([claude_read(40.0)]);
    assert_eq!(told(&same), []);
    let answered = served.batch([served.append_claude_answer("msg_new")]);
    assert_eq!(trace(&answered), ["own", "mac"]);
    assert_eq!(told(&answered), []);
    served.move_clock("2026-12-05T12:00:22Z");
    let next_day = served.pass(IDLE);
    assert!(trace(&next_day).contains(&"mac".to_string()));
    assert_eq!(told(&next_day), []);

    let changed = served.batch([claude_read(41.0)]);
    assert_eq!(told(&changed), [("mac", &claude_told(41.0)[..])]);
    let gone = served.batch([reading(Provider::Claude, &[], Some("no answer"))]);
    assert_eq!(told(&gone), [("mac", &[][..])]);
    served.stop();
}

#[test]
fn every_view_of_a_peer_is_answered_with_the_limits_also_after_a_new_start() {
    let served = started("limits-view");
    served.batch([claude_read(40.0)]);
    let limits = claude_told(40.0);
    for restart in [false, false, true] {
        if restart {
            let restarted = served.batch([DataEvent::PeersWanted(true), claude_read(40.0)]);
            assert_eq!(told(&restarted), []);
        }
        let heard = served.batch([joins("mac", &on_period(Period::Today))]);
        assert_eq!(told(&heard), [("mac", &limits[..])], "{restart}");
    }
    served.stop();
}
