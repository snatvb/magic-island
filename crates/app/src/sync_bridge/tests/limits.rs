use magic_island_domain::limits::{LimitKind, LimitWindow};
use magic_island_island::MachineLimits;
use magic_island_settings::AgentSwitches;

use super::*;

fn claude_limits() -> Vec<MachineLimits> {
    vec![MachineLimits {
        provider: Provider::Claude,
        windows: vec![LimitWindow {
            kind: LimitKind::SevenDay,
            used_percent: 25.0,
            window_minutes: LimitKind::SevenDay.minutes(),
            resets_at: Some(local(25, 12, 0)),
        }],
    }]
}

fn machines_with_limits(snapshot: &IslandSnapshot) -> Vec<&str> {
    let others = snapshot.other_limits.iter();
    others.map(|other| other.machine.as_str()).collect()
}

fn switch_claude_limits_off(desk: &Desk) {
    let mut agents = AgentSwitches::default();
    agents.toggle_limits(Provider::Claude.key());
    desk.switches.set_agents(agents);
}

#[test]
fn limits_of_a_machine_are_shown_after_the_interval_and_leave_with_it() {
    let desk = Desk::with_own_and_peer(&running(1, 1.0), &running(1, 2.0));
    desk.hub_events.limits("mac", claude_limits());
    assert_eq!(desk.newly_shown(), []);
    assert_eq!(desk.tick_at(4_999, false), []);
    let shown = desk.tick_at(5_000, false);
    assert_eq!(shown.len(), 1);
    assert_eq!(machines_with_limits(&shown[0]), ["mac"]);
    assert_eq!(shown[0].own_machine.as_deref(), Some("pc"));

    desk.hub_events.left("mac");
    let left = desk.newly_shown().pop().unwrap();
    assert_eq!(machines_with_limits(&left), [""; 0]);
    assert_eq!(left.own_machine, None);
}

#[test]
fn switching_the_limits_of_an_agent_off_hides_them_within_a_tick() {
    let desk = Desk::with_own_and_peer(&running(1, 1.0), &running(1, 2.0));
    desk.hub_events.limits("mac", claude_limits());
    desk.tick_at(5_000, false);

    switch_claude_limits_off(&desk);
    let shown = desk.tick_at(6_000, false).pop().unwrap();
    assert_eq!(machines_with_limits(&shown), [""; 0]);
    assert_eq!(desk.tick_at(60_000, false), []);
}

#[test]
fn an_agent_switched_off_before_sync_starts_costs_no_extra_draw() {
    let desk = Desk::switched_off(Arc::new(OnlyMac(None)));
    switch_claude_limits_off(&desk);
    desk.bridge.own_changed(running(1, 1.0));
    desk.bridge.apply(&named(Some("pc")));
    desk.newly_shown();
    assert_eq!(desk.tick_at(1_000, false), []);
}

#[test]
fn limits_reach_a_connected_machine_and_nobody_without_sync() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let desk = Desk::switched_off(Arc::new(OnlyMac(Some(address))));
    let mut output = desk.bridge.peer_output();
    output.limits("mac", &[]);
    desk.bridge.apply(&named(Some("pc")));
    output.own_view(ViewSettings::default());
    let mut mac = Mac::dialled(listener);
    assert_eq!(mac.read(), hello("pc"));
    assert_eq!(mac.read(), Message::View(Box::default()));

    output.limits("mac", &claude_limits());
    assert_eq!(mac.read(), Message::Limits(claude_limits()));
}
