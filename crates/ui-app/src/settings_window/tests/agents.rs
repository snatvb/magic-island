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

fn with_codex(on: bool) -> [(String, bool); 5] {
    [
        ("Claude".to_string(), true),
        ("OpenCode".to_string(), true),
        ("Codex".to_string(), on),
        ("Antigravity".to_string(), true),
        ("Grok Build".to_string(), true),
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

fn shown_agent(window: &AppWindow, provider: Provider) -> String {
    window
        .global::<crate::AgentLook>()
        .invoke_shown_name(provider.key().into(), provider.name().into())
        .to_string()
}

fn session_row_name(window: &AppWindow, provider: Provider) -> String {
    state(window)
        .get_session_switch_rows()
        .iter()
        .find(|row| row.provider == provider.key())
        .expect("a session switch row")
        .name
        .to_string()
}

#[test]
fn grok_build_is_renamed_to_cursor_and_back_without_touching_other_agents() {
    let rig = rig("agent-grok-name", Some("zebra = 1\n"), Vec::new());
    for (index, name, word) in [(1, "Cursor", "cursor"), (0, "Grok Build", "grok_build")] {
        state(&rig.window).invoke_choice_changed("grok_name".into(), index);
        assert_eq!(shown_agent(&rig.window, Provider::Grok), name);
        assert_eq!(session_row_name(&rig.window, Provider::Grok), name);
        assert_eq!(shown_agent(&rig.window, Provider::Codex), "Codex");
        assert_eq!(
            magic_island_ui_island::agent_look::shown_name(&rig.island, Provider::Grok),
            name
        );
        let sources: Vec<String> = choice_options(&rig.window, "limits_from")
            .iter()
            .map(|source| source.to_string())
            .collect();
        assert_eq!(
            sources,
            [
                "Most spent",
                "Claude",
                "OpenCode",
                "Codex",
                "Antigravity",
                name
            ]
        );
        let text = std::fs::read_to_string(&rig.path).unwrap();
        assert!(text.contains(&format!("grok_name = \"{word}\"")), "{text}");
    }
}

#[test]
fn a_saved_cursor_name_is_shown_when_the_window_opens() {
    let rig = rig(
        "agent-grok-name-saved",
        Some("grok_name = \"cursor\"\n"),
        Vec::new(),
    );
    assert_eq!(shown_agent(&rig.window, Provider::Grok), "Cursor");
    assert_eq!(choice_selected(&rig.window, "grok_name"), 1);
}

#[test]
fn a_cursor_key_is_kept_in_its_own_file_and_asks_for_the_limits_again() {
    let rig = rig("cursor-key", Some("zebra = 1\n"), Vec::new());
    let (wake, woken) = mpsc::channel();
    rig.panel.attach_wake(wake);
    let file = magic_island_store::cursor_key_file(&rig.path);
    let stored = || magic_island_store::load_cursor_key(&file);

    for (text, status) in [
        ("  ", ""),
        ("two words", "Not saved: this is not an API key"),
    ] {
        state(&rig.window).invoke_cursor_key_entered(text.into());
        assert_eq!(state(&rig.window).get_status(), status);
        assert!(!state(&rig.window).get_cursor_key_saved(), "{text:?}");
        assert_eq!(stored(), None, "{text:?}");
    }
    assert_eq!(woken.try_iter().count(), 0);

    state(&rig.window).invoke_cursor_key_entered(" crsr_1 ".into());
    assert!(state(&rig.window).get_cursor_key_saved());
    assert_eq!(stored().as_deref(), Some("crsr_1"));
    assert_eq!(woken.try_iter().count(), 1);
    let settings = std::fs::read_to_string(&rig.path).unwrap();
    assert!(!settings.contains("crsr_1"), "{settings}");

    state(&rig.window).invoke_cursor_key_removed();
    assert!(!state(&rig.window).get_cursor_key_saved());
    assert_eq!(stored(), None);
    assert_eq!(woken.try_iter().count(), 1);
}
