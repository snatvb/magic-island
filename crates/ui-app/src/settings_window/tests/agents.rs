use super::panel_limits::{Rig, rig};
use super::*;
use magic_island_domain::session::Provider;

fn session_rows(rig: &Rig) -> Vec<(String, bool)> {
    state(&rig.window)
        .get_session_switch_rows()
        .iter()
        .map(|row| (row.name.to_string(), row.on))
        .collect()
}

fn with_codex(on: bool) -> [(String, bool); 3] {
    [
        ("Claude".to_string(), true),
        ("OpenCode".to_string(), true),
        ("Codex".to_string(), on),
    ]
}

fn stored_agents(path: &Path) -> magic_island_settings::AgentSwitches {
    Settings::from_toml(&std::fs::read_to_string(path).unwrap())
        .unwrap()
        .agents
}

#[test]
fn a_sessions_switch_hides_the_agent_sessions_and_saves_them_until_switched_back() {
    let rig = rig("agent-sessions", Some("zebra = 1\n"), Vec::new());
    assert_eq!(session_rows(&rig), with_codex(true));
    state(&rig.window).invoke_agent_sessions_toggled("codex".into());
    assert!(!rig.panel.speed.sessions_shown(Provider::Codex));
    assert_eq!(session_rows(&rig), with_codex(false));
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
