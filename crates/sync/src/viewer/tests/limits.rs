use chrono::TimeDelta;

use magic_island_domain::limits::{LimitKind, PaceVerdict};
use magic_island_domain::session::Provider;
use magic_island_island::{IslandSnapshot, LimitBar, LimitGroup, MachineLimits, OtherLimits};
use magic_island_settings::{AgentSwitches, MachineIcon};

use super::{Clock, idle, running, viewer_with};
use crate::fixtures::{NOW_MILLIS, at, week_limits};
use crate::viewer::Viewer;

const HOUR: i64 = 60;
const DAY: i64 = 24 * HOUR;

fn claude(resets_in_minutes: i64) -> MachineLimits {
    week_limits(Provider::Claude, resets_in_minutes)
}

fn codex(resets_in_minutes: i64) -> MachineLimits {
    week_limits(Provider::Codex, resets_in_minutes)
}

fn own_with(groups: Vec<LimitGroup>) -> IslandSnapshot {
    IslandSnapshot {
        limit_groups: groups,
        ..idle(1.0)
    }
}

fn own_claude(resets_in_minutes: i64) -> IslandSnapshot {
    let resets_at = Some(at(NOW_MILLIS) + TimeDelta::minutes(resets_in_minutes));
    let bar = LimitBar {
        kind: LimitKind::SevenDay,
        remaining_percent: 50.0,
        time_left_percent: 50.0,
        verdict: PaceVerdict::OnTrack,
        resets_at,
    };
    own_with(vec![LimitGroup::new(Provider::Claude, vec![bar])])
}

fn shown(snapshot: &IslandSnapshot) -> Vec<(&str, Provider)> {
    let others = snapshot.other_limits.iter();
    others
        .filter(|other| !other.repeats)
        .map(|other| (other.machine.as_str(), other.limits.provider))
        .collect()
}

fn named_viewer() -> Viewer {
    Viewer::new("work-pc", MachineIcon::Desktop, Default::default())
}

#[test]
fn limits_of_the_others_come_by_machine_then_agent_and_leave_the_own_ones_alone() {
    let clock = Clock::new();
    let own = own_claude(DAY);
    let mut viewer = named_viewer();
    viewer.peer_joined("Mac", MachineIcon::Laptop, clock.at(0));
    viewer.peer_limits("nas", vec![codex(3 * HOUR)]);
    viewer.peer_limits("Mac", vec![claude(2 * HOUR), codex(5 * HOUR)]);
    let seen = viewer.own_changed(own.clone(), clock.at(0));
    let told = |machine: &str, icon, limits| OtherLimits {
        machine: machine.to_string(),
        icon,
        limits,
        repeats: false,
    };
    assert_eq!(
        seen.other_limits,
        [
            told("Mac", MachineIcon::Laptop, claude(2 * HOUR)),
            told("Mac", MachineIcon::Laptop, codex(5 * HOUR)),
            told("nas", MachineIcon::Desktop, codex(3 * HOUR)),
        ]
    );
    assert_eq!(seen.own_machine.as_deref(), Some("work-pc"));
    assert_eq!(seen.limit_groups, own.limit_groups);
    assert_eq!(seen.rings, own.rings);
}

#[test]
fn one_account_is_seen_once_the_own_first_and_then_by_name() {
    let mut failed = LimitGroup::new(Provider::Claude, Vec::new());
    failed.problem = Some("no answer".to_string());
    for (own, expected) in [
        (own_claude(DAY + 2), vec![("mac", Provider::Codex)]),
        (
            own_claude(2 * DAY),
            vec![("mac", Provider::Claude), ("mac", Provider::Codex)],
        ),
        (
            own_with(vec![failed]),
            vec![("mac", Provider::Claude), ("mac", Provider::Codex)],
        ),
    ] {
        let clock = Clock::new();
        let mut viewer = named_viewer();
        viewer.peer_limits("nas", vec![claude(DAY), codex(HOUR + 1)]);
        viewer.peer_limits("mac", vec![claude(DAY + 1), codex(HOUR)]);
        let seen = viewer.own_changed(own, clock.at(0));
        assert_eq!(shown(&seen), expected);
    }
}

#[test]
fn without_limits_of_others_this_machine_is_not_named() {
    let clock = Clock::new();
    let mut viewer = named_viewer();
    viewer.peer_limits("mac", vec![claude(DAY)]);
    let own = own_claude(DAY);
    let seen = viewer.own_changed(own.clone(), clock.at(0));
    assert_eq!(seen.own_machine, None);
    assert_eq!(seen.limit_groups, own.limit_groups);
    assert_eq!(shown(&seen), []);
}

#[test]
fn an_account_seen_before_is_kept_as_a_repeat_of_its_machine() {
    let clock = Clock::new();
    let mut viewer = named_viewer();
    viewer.peer_limits("mac", vec![claude(DAY), codex(DAY)]);
    viewer.peer_limits("nas", vec![codex(DAY + 1)]);
    let seen = viewer.own_changed(own_claude(DAY), clock.at(0));
    let others = seen.other_limits.iter();
    let kept: Vec<_> = others
        .map(|other| (other.machine.as_str(), &other.limits, other.repeats))
        .collect();
    assert_eq!(
        kept,
        [
            ("mac", &claude(DAY), true),
            ("mac", &codex(DAY), false),
            ("nas", &codex(DAY + 1), true),
        ]
    );
}

#[test]
fn new_limits_wait_for_the_interval_and_equal_ones_change_nothing() {
    let clock = Clock::new();
    let mut viewer = viewer_with(&idle(1.0), &[("mac", &idle(2.0))], clock.at(0));
    let mut draw_at = 0;
    for (limits, expected) in [
        (vec![claude(DAY)], vec![("mac", Provider::Claude)]),
        (Vec::new(), Vec::new()),
    ] {
        viewer.peer_limits("mac", limits.clone());
        assert_eq!(viewer.tick(clock.at(draw_at + 4_999)), None);
        draw_at += 5_000;
        let seen = viewer.tick(clock.at(draw_at)).unwrap();
        assert_eq!(shown(&seen), expected);

        viewer.peer_limits("mac", limits);
        assert_eq!(viewer.tick(clock.at(draw_at + 60_000)), None);
        assert_eq!(viewer.own_changed(idle(1.0), clock.at(draw_at)), seen);
    }
}

#[test]
fn a_machine_that_left_has_no_limits_until_it_tells_them_again() {
    let clock = Clock::new();
    let mut viewer = viewer_with(&idle(1.0), &[("mac", &idle(2.0))], clock.at(0));
    viewer.peer_limits("mac", vec![claude(DAY)]);
    viewer.tick(clock.at(5_000)).unwrap();

    let left = viewer.peer_left("Mac", clock.at(5_001)).unwrap();
    assert_eq!(shown(&left), []);
    let back = viewer.peer_changed("mac", running(1, 2.0), clock.at(5_002));
    assert_eq!(shown(&back.unwrap()), []);
    viewer.peer_limits("mac", vec![claude(DAY)]);
    let told = viewer.tick(clock.at(10_002)).unwrap();
    assert_eq!(shown(&told), [("mac", Provider::Claude)]);
}

#[test]
fn a_machine_that_told_only_its_limits_leaves_with_them() {
    let clock = Clock::new();
    let mut viewer = viewer_with(&idle(1.0), &[], clock.at(0));
    viewer.peer_limits("mac", vec![claude(DAY)]);
    assert!(viewer.tick(clock.at(5_000)).is_some());
    let left = viewer.peer_left("mac", clock.at(5_001));
    assert_eq!(left, Some(idle(1.0)));
}

#[test]
fn an_agent_with_its_limits_switched_off_here_is_not_shown_from_the_next_tick() {
    let clock = Clock::new();
    let mut viewer = viewer_with(&idle(1.0), &[("mac", &idle(2.0))], clock.at(0));
    viewer.peer_limits("mac", vec![claude(DAY), codex(DAY)]);
    viewer.tick(clock.at(5_000)).unwrap();
    let mut agents = AgentSwitches::default();
    agents.toggle_limits(Provider::Claude.key());

    viewer.switch_agents(agents.clone());
    let seen = viewer.tick(clock.at(5_001)).unwrap();
    assert_eq!(shown(&seen), [("mac", Provider::Codex)]);

    viewer.switch_agents(agents);
    assert_eq!(viewer.tick(clock.at(60_000)), None);
}
