use super::*;
use magic_island_domain::session::Provider;

fn switches(sessions: &[&str], limits: &[&str]) -> AgentSwitches {
    AgentSwitches {
        sessions_off: sessions.iter().map(|key| key.to_string()).collect(),
        limits_off: limits.iter().map(|key| key.to_string()).collect(),
    }
}

#[test]
fn the_agents_table_reads_and_writes_back_the_same_sets() {
    let text = "[agents]\nsessions_off = [\"codex\"]\nlimits_off = [\"claude\", \"opencode\"]\n";
    let settings = Settings::from_toml(text).unwrap();
    assert_eq!(
        settings.agents,
        switches(&["codex"], &["claude", "opencode"])
    );
    let written = settings.to_toml();
    assert!(written.contains("[agents]"), "{written}");
    assert_eq!(Settings::from_toml(&written).unwrap(), settings);
}

#[test]
fn a_broken_agents_table_keeps_the_rest_of_the_file_and_the_strings_it_can_read() {
    let broken = Settings::from_toml("show_speed = true\nagents = 3\n").unwrap();
    assert!(broken.show_speed);
    assert!(broken.agents.is_empty());
    let mixed = Settings::from_toml(
        "show_speed = true\n[agents]\nsessions_off = \"codex\"\nlimits_off = [1, \"gemini\", true]\n",
    )
    .unwrap();
    assert!(mixed.show_speed);
    assert_eq!(mixed.agents, switches(&[], &["gemini"]));
}

#[test]
fn toggling_twice_brings_the_agent_back() {
    let mut agents = AgentSwitches::default();
    agents.toggle_sessions("codex");
    agents.toggle_limits("claude");
    assert_eq!(agents, switches(&["codex"], &["claude"]));
    agents.toggle_sessions("codex");
    agents.toggle_limits("claude");
    assert!(agents.is_empty());
}

#[test]
fn with_agent_switches_writes_only_its_table_and_drops_it_when_empty() {
    let base = "zebra = 1\n[panel_limits]\nhidden_agents = [\"codex\"]\n";
    let written = with_agent_switches(base, &switches(&["claude"], &[])).unwrap();
    assert!(written.contains("zebra = 1"), "{written}");
    assert!(written.contains("hidden_agents"), "{written}");
    assert_eq!(
        Settings::from_toml(&written).unwrap().agents,
        switches(&["claude"], &[])
    );
    let cleared = with_agent_switches(&written, &AgentSwitches::default()).unwrap();
    assert!(!cleared.contains("[agents]"), "{cleared}");
    assert!(cleared.contains("zebra = 1"), "{cleared}");
    assert_eq!(
        with_agent_switches("limits_off = ", &AgentSwitches::default()),
        None
    );
}

#[test]
fn a_switched_off_agent_hides_only_the_part_that_is_off() {
    let agents = switches(&["codex"], &["claude"]);
    let rows = [
        (Provider::Claude, true, false),
        (Provider::OpenCode, true, true),
        (Provider::Codex, false, true),
        (Provider::Antigravity, true, true),
        (Provider::Grok, true, true),
    ];
    for (provider, sessions, limits) in rows {
        assert_eq!(
            agents.sessions_shown(provider),
            sessions,
            "sessions of {}",
            provider.name()
        );
        assert_eq!(
            agents.limits_shown(provider),
            limits,
            "limits of {}",
            provider.name()
        );
    }
}
