use super::*;
use crate::island::{LimitBar, LimitGroup};
use crate::limits::{LimitKind, PaceVerdict};
use crate::session::Provider;

fn fable() -> LimitKind {
    LimitKind::SevenDayModel("fable".to_string())
}

fn bar(kind: LimitKind) -> LimitBar {
    LimitBar {
        kind,
        remaining_percent: 50.0,
        time_left_percent: 50.0,
        verdict: PaceVerdict::OnTrack,
        resets_at: None,
    }
}

fn group(provider: Provider, kinds: Vec<LimitKind>) -> LimitGroup {
    LimitGroup::new(provider, kinds.into_iter().map(bar).collect())
}

fn hidden(agents: &[&str], windows: &[&str]) -> HiddenLimits {
    HiddenLimits {
        hidden_agents: agents.iter().map(|agent| agent.to_string()).collect(),
        hidden_windows: windows.iter().map(|window| window.to_string()).collect(),
    }
}

fn chip_ids(row: &LimitSwitchRow) -> Vec<&str> {
    row.windows
        .iter()
        .map(|window| window.id.as_str())
        .collect()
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
    ]
    .iter()
    .map(|kind| full_window_id(Provider::Claude, kind))
    .collect();
    assert_eq!(
        ids,
        ["claude:5h", "claude:7d", "claude:30d", "claude:7d:fable"]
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
fn toggling_twice_brings_the_entry_back() {
    let mut limits = HiddenLimits::default();
    limits.toggle_agent("codex");
    limits.toggle_window("claude:5h");
    assert_eq!(limits, hidden(&["codex"], &["claude:5h"]));
    limits.toggle_agent("codex");
    limits.toggle_window("claude:5h");
    assert!(limits.is_empty());
}

#[test]
fn settings_rows_follow_the_agent_order_and_the_panel_bar_order() {
    let groups = vec![
        group(
            Provider::Codex,
            vec![LimitKind::FiveHour, LimitKind::SevenDay],
        ),
        group(
            Provider::Claude,
            vec![
                LimitKind::FiveHour,
                LimitKind::SevenDayModel("opus".to_string()),
                fable(),
            ],
        ),
    ];
    let rows = limit_switch_rows(&groups, &hidden(&[], &["claude:7d:alpha", "claude:30d"]));
    let providers: Vec<Provider> = rows.iter().map(|row| row.provider).collect();
    assert_eq!(providers, [Provider::Claude, Provider::Codex]);
    assert_eq!(
        chip_ids(&rows[0]),
        [
            "claude:5h",
            "claude:7d:opus",
            "claude:7d:fable",
            "claude:30d",
            "claude:7d:alpha"
        ]
    );
    assert_eq!(chip_ids(&rows[1]), ["codex:5h", "codex:7d"]);
    assert!(rows.iter().all(|row| row.shown));
}

#[test]
fn settings_rows_keep_a_hidden_agent_without_limits_and_its_hidden_windows() {
    let groups = vec![group(Provider::Claude, vec![LimitKind::FiveHour])];
    let limits = hidden(
        &["codex", "gemini"],
        &["codex:7d", "claude:7d:fable", "gemini:5h", "claude:1d"],
    );
    let rows = limit_switch_rows(&groups, &limits);
    let providers: Vec<Provider> = rows.iter().map(|row| row.provider).collect();
    assert_eq!(providers, [Provider::Claude, Provider::Codex]);
    assert_eq!(chip_ids(&rows[0]), ["claude:5h", "claude:7d:fable"]);
    let shown: Vec<bool> = rows[0].windows.iter().map(|window| window.shown).collect();
    assert_eq!(shown, [true, false]);
    assert!(rows[0].shown);
    assert!(!rows[1].shown);
    assert_eq!(chip_ids(&rows[1]), ["codex:7d"]);
    assert!(!rows[1].windows[0].shown);
}

#[test]
fn no_groups_and_nothing_hidden_give_no_rows() {
    assert!(limit_switch_rows(&[], &HiddenLimits::default()).is_empty());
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

#[test]
fn a_hidden_thirty_day_window_of_an_agent_without_limits_keeps_its_chip() {
    let rows = limit_switch_rows(&[], &hidden(&[], &["codex:30d"]));
    assert_eq!(rows.len(), 1);
    assert_eq!(chip_ids(&rows[0]), ["codex:30d"]);
    assert!(rows[0].shown);
}

#[test]
fn stored_windows_of_an_agent_without_limits_follow_the_panel_order() {
    let rows = limit_switch_rows(&[], &hidden(&[], &["codex:30d", "codex:5h", "codex:7d"]));
    assert_eq!(chip_ids(&rows[0]), ["codex:5h", "codex:7d", "codex:30d"]);
}

#[test]
fn a_hidden_agent_without_limits_or_hidden_windows_still_gets_a_row() {
    let rows = limit_switch_rows(&[], &hidden(&["codex"], &[]));
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].provider, Provider::Codex);
    assert!(!rows[0].shown);
    assert!(rows[0].windows.is_empty());
}

#[test]
fn a_group_of_model_windows_only_gets_no_row_unless_it_is_named_in_the_hidden_sets() {
    let groups = vec![group(Provider::Claude, vec![fable()])];
    assert!(limit_switch_rows(&groups, &HiddenLimits::default()).is_empty());
    let named = limit_switch_rows(&groups, &hidden(&["claude"], &[]));
    assert_eq!(named.len(), 1);
    assert!(named[0].windows.is_empty());
}
