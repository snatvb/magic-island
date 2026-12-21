use super::*;
use crate::LimitBar;
use magic_island_domain::limits::PaceVerdict;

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
fn a_stored_five_hour_model_window_keeps_its_chip_before_its_week() {
    let rows = limit_switch_rows(&[], &hidden(&[], &["claude:7d:fable", "claude:5h:fable"]));
    assert_eq!(chip_ids(&rows[0]), ["claude:5h:fable", "claude:7d:fable"]);
    assert_eq!(
        rows[0].windows[0].kind,
        LimitKind::FiveHourModel("fable".to_string())
    );
}

#[test]
fn a_group_of_model_windows_only_gets_no_row_unless_it_is_named_in_the_hidden_sets() {
    let groups = vec![group(Provider::Claude, vec![fable()])];
    assert!(limit_switch_rows(&groups, &HiddenLimits::default()).is_empty());
    let named = limit_switch_rows(&groups, &hidden(&["claude"], &[]));
    assert_eq!(named.len(), 1);
    assert!(named[0].windows.is_empty());
}

#[test]
fn a_group_with_a_problem_gets_a_row_even_without_plan_bars() {
    let mut failing = LimitGroup::new(Provider::Codex, Vec::new());
    failing.problem = Some("codex gave no usage answer in time".to_string());
    let rows = limit_switch_rows(&[failing], &HiddenLimits::default());
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].provider, Provider::Codex);
    assert!(rows[0].windows.is_empty());
}
