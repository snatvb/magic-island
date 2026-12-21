use super::panel_limits::{Rig, rig};
use super::*;
use magic_island_domain::session::Provider;

fn agent_rows(rig: &Rig) -> Vec<(String, bool, bool)> {
    state(&rig.window)
        .get_agent_switch_rows()
        .iter()
        .map(|row| (row.name.to_string(), row.has_sessions, row.has_limits))
        .collect()
}

fn stored_agents(path: &Path) -> magic_island_settings::AgentSwitches {
    Settings::from_toml(&std::fs::read_to_string(path).unwrap())
        .unwrap()
        .agents
}

#[test]
fn each_agent_gets_a_row_with_the_switches_it_has() {
    let rig = rig("agent-rows", Some("zebra = 1\n"), Vec::new());
    assert_eq!(
        agent_rows(&rig),
        [
            ("Claude".to_string(), true, true),
            ("OpenCode".to_string(), true, false),
            ("Codex".to_string(), true, true),
            ("Antigravity".to_string(), false, true),
        ]
    );
}

#[test]
fn a_sessions_switch_hides_the_agent_sessions_and_saves_them_until_switched_back() {
    let rig = rig("agent-sessions", Some("zebra = 1\n"), Vec::new());
    state(&rig.window).invoke_agent_sessions_toggled("codex".into());
    assert!(!rig.panel.speed.sessions_shown(Provider::Codex));
    assert!(
        !state(&rig.window)
            .get_agent_switch_rows()
            .row_data(2)
            .unwrap()
            .sessions_on
    );
    assert_eq!(state(&rig.window).get_status(), "✓ Saved");
    assert_eq!(
        stored_agents(&rig.path).sessions_off,
        ["codex".to_string()].into()
    );
    state(&rig.window).invoke_agent_sessions_toggled("codex".into());
    assert!(rig.panel.speed.sessions_shown(Provider::Codex));
    assert!(stored_agents(&rig.path).sessions_off.is_empty());
}

#[test]
fn turning_an_agent_limits_switch_back_on_asks_for_one_limits_refresh() {
    let rig = rig("agent-limits-wake", Some("zebra = 1\n"), Vec::new());
    let (wake, woken) = mpsc::channel();
    rig.panel.attach_wake(wake);
    state(&rig.window).invoke_agent_limits_toggled("antigravity".into());
    assert_eq!(woken.try_iter().count(), 0);
    state(&rig.window).invoke_agent_limits_toggled("antigravity".into());
    assert_eq!(woken.try_iter().count(), 1);
}
