use super::*;
use magic_island_domain::limits::LimitKind;
use magic_island_domain::session::Provider;

fn fable() -> LimitKind {
    LimitKind::SevenDayModel("fable".to_string())
}

fn hidden(agents: &[&str], windows: &[&str]) -> HiddenLimits {
    HiddenLimits {
        hidden_agents: agents.iter().map(|agent| agent.to_string()).collect(),
        hidden_windows: windows.iter().map(|window| window.to_string()).collect(),
    }
}

#[test]
fn the_panel_limits_table_reads_and_writes_back_the_same_sets() {
    let text = "[panel_limits]\nhidden_agents = [\"codex\"]\nhidden_windows = [\"claude:5h\", \"claude:7d:fable\"]\n";
    let settings = Settings::from_toml(text).unwrap();
    assert_eq!(
        settings.panel_limits,
        hidden(&["codex"], &["claude:5h", "claude:7d:fable"])
    );
    let written = settings.to_toml();
    assert!(written.contains("[panel_limits]"), "{written}");
    assert_eq!(Settings::from_toml(&written).unwrap(), settings);
}

#[test]
fn a_missing_panel_limits_table_shows_everything() {
    let settings = Settings::from_toml("show_speed = true\n").unwrap();
    assert!(settings.panel_limits.is_empty());
    assert!(
        settings
            .panel_limits
            .bar_shown(Provider::Claude, &LimitKind::FiveHour)
    );
}

#[test]
fn a_broken_panel_limits_table_keeps_the_rest_of_the_file_and_the_strings_it_can_read() {
    let broken = Settings::from_toml("show_speed = true\npanel_limits = 3\n").unwrap();
    assert!(broken.show_speed);
    assert!(broken.panel_limits.is_empty());
    let mixed = Settings::from_toml(
        "show_speed = true\n[panel_limits]\nhidden_agents = \"codex\"\nhidden_windows = [1, \"gemini:1d\", true]\n",
    )
    .unwrap();
    assert!(mixed.show_speed);
    assert_eq!(mixed.panel_limits, hidden(&[], &["gemini:1d"]));
}

#[test]
fn an_empty_panel_limits_table_is_not_written() {
    assert!(
        !Settings::default().to_toml().contains("panel_limits"),
        "{}",
        Settings::default().to_toml()
    );
    let stored = "zebra = 1\n[panel_limits]\nhidden_agents = [\"codex\"]\n";
    let cleared = with_panel_limits(stored, &HiddenLimits::default()).unwrap();
    assert!(!cleared.contains("panel_limits"), "{cleared}");
    assert!(cleared.contains("zebra = 1"), "{cleared}");
}

#[test]
fn with_panel_limits_writes_only_its_table_and_refuses_a_broken_file() {
    let base = "zebra = 1\nshow_speed = true\n[prices.\"m\"]\ninput = 1.0\n";
    let written = with_panel_limits(base, &hidden(&[], &["claude:7d:fable"])).unwrap();
    assert!(written.contains("zebra = 1"), "{written}");
    assert!(written.contains("[prices.m]"), "{written}");
    assert_eq!(
        Settings::from_toml(&written).unwrap().panel_limits,
        hidden(&[], &["claude:7d:fable"])
    );
    assert_eq!(
        with_panel_limits("show_speed = ", &HiddenLimits::default()),
        None
    );
}

#[test]
fn window_ids_name_the_window_and_a_model_in_lowercase() {
    let ids: Vec<String> = [
        LimitKind::FiveHour,
        LimitKind::SevenDay,
        LimitKind::Month,
        LimitKind::SevenDayModel("Fable".to_string()),
        LimitKind::FiveHourModel("Fable".to_string()),
        LimitKind::MonthPool("Other".to_string()),
    ]
    .iter()
    .map(|kind| full_window_id(Provider::Claude, kind))
    .collect();
    assert_eq!(
        ids,
        [
            "claude:5h",
            "claude:7d",
            "claude:30d",
            "claude:7d:fable",
            "claude:5h:fable",
            "claude:30d:other"
        ]
    );
}

#[test]
fn a_hidden_agent_hides_every_bar_and_a_hidden_window_hides_only_its_bar() {
    let limits = hidden(&["codex"], &["claude:7d:fable"]);
    assert!(!limits.bar_shown(Provider::Codex, &LimitKind::FiveHour));
    assert!(!limits.bar_shown(Provider::Claude, &fable()));
    assert!(limits.bar_shown(Provider::Claude, &LimitKind::SevenDay));
    assert!(limits.bar_shown(
        Provider::Claude,
        &LimitKind::SevenDayModel("opus".to_string())
    ));
}

#[test]
fn a_window_click_hides_the_agent_with_its_last_window_and_brings_back_only_that_window() {
    let windows = ["claude:5h", "claude:7d"];
    let rows = [
        ("claude:5h", hidden(&[], &["claude:5h"])),
        (
            "claude:7d",
            hidden(&["claude"], &["claude:5h", "claude:7d"]),
        ),
        ("claude:7d", hidden(&[], &["claude:5h"])),
        ("claude:5h", hidden(&[], &[])),
    ];
    let mut limits = HiddenLimits::default();
    for (step, (clicked, expected)) in rows.into_iter().enumerate() {
        limits.toggle_window(Provider::Claude, clicked, &windows);
        assert_eq!(limits, expected, "click {step} on {clicked}");
    }
}

#[test]
fn a_window_click_on_an_agent_hidden_as_a_whole_shows_only_that_window() {
    let mut limits = hidden(&["claude", "codex"], &[]);
    limits.toggle_window(
        Provider::Claude,
        "claude:7d",
        &["claude:5h", "claude:7d", "claude:7d:fable"],
    );
    assert_eq!(
        limits,
        hidden(&["codex"], &["claude:5h", "claude:7d:fable"])
    );
}

#[test]
fn a_hand_typed_entry_in_capitals_still_hides_its_agent_and_window() {
    let text = "[panel_limits]
hidden_agents = [\"Codex\", \"codex\"]
hidden_windows = [\"claude:7d:Fable\"]
";
    let limits = Settings::from_toml(text).unwrap().panel_limits;
    assert_eq!(limits, hidden(&["codex"], &["claude:7d:fable"]));
    assert!(!limits.agent_shown(Provider::Codex));
    assert!(!limits.bar_shown(Provider::Claude, &fable()));
}
