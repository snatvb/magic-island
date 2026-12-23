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

fn hiding(agents: &[&str], windows: &[&str]) -> Settings {
    Settings {
        panel_limits: HiddenLimits {
            hidden_agents: agents.iter().map(|agent| agent.to_string()).collect(),
            hidden_windows: windows.iter().map(|window| window.to_string()).collect(),
        },
        ..Settings::default()
    }
}

fn row_of(rows: &[LimitSwitchRow], provider: Provider) -> &LimitSwitchRow {
    rows.iter()
        .find(|row| row.provider == provider)
        .expect("a row for the agent")
}

fn shown(row: &LimitSwitchRow) -> Vec<bool> {
    row.windows.iter().map(|window| window.shown).collect()
}

#[test]
fn chips_follow_the_panel_bar_order_with_stored_windows_last() {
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
    let settings = hiding(
        &["gemini"],
        &[
            "claude:7d:alpha",
            "claude:30d:other",
            "claude:30d",
            "claude:7d:fable",
            "gemini:5h",
            "claude:1d",
        ],
    );
    let rows = limit_switch_rows(&groups, &settings, &[]);
    let claude = row_of(&rows, Provider::Claude);
    assert_eq!(
        claude.window_ids(),
        [
            "claude:5h",
            "claude:7d:opus",
            "claude:7d:fable",
            "claude:30d",
            "claude:30d:other",
            "claude:7d:alpha"
        ]
    );
    assert_eq!(shown(claude), [true, true, false, false, false, false]);
    assert_eq!(
        row_of(&rows, Provider::Codex).window_ids(),
        ["codex:5h", "codex:7d"]
    );
}

#[test]
fn every_agent_with_limits_has_a_row_that_follows_its_limits_switch() {
    let mut settings = Settings::default();
    settings.agents.toggle_limits("codex");
    let rows: Vec<(Provider, bool, usize)> = limit_switch_rows(&[], &settings, &[])
        .iter()
        .map(|row| (row.provider, row.on, row.windows.len()))
        .collect();
    assert_eq!(
        rows,
        [
            (Provider::Claude, true, 0),
            (Provider::Codex, false, 0),
            (Provider::Antigravity, true, 0),
            (Provider::Grok, true, 0),
        ]
    );
}

#[test]
fn an_agent_hidden_from_the_panel_has_its_limits_on_and_every_chip_off() {
    let groups = vec![group(
        Provider::Codex,
        vec![LimitKind::FiveHour, LimitKind::SevenDay],
    )];
    let rows = limit_switch_rows(&groups, &hiding(&["codex"], &["codex:5h"]), &[]);
    let codex = row_of(&rows, Provider::Codex);
    assert!(codex.on);
    assert_eq!(shown(codex), [false, false]);
}

#[test]
fn stored_windows_of_an_agent_without_limits_follow_the_panel_order() {
    let settings = hiding(
        &[],
        &[
            "codex:7d:fable",
            "codex:30d",
            "codex:5h:fable",
            "codex:5h",
            "codex:7d",
        ],
    );
    let rows = limit_switch_rows(&[], &settings, &[]);
    let codex = row_of(&rows, Provider::Codex);
    assert_eq!(
        codex.window_ids(),
        [
            "codex:5h",
            "codex:7d",
            "codex:30d",
            "codex:5h:fable",
            "codex:7d:fable"
        ]
    );
    assert_eq!(
        codex.windows[3].kind,
        LimitKind::FiveHourModel("fable".to_string())
    );
}

#[test]
fn a_group_of_model_windows_only_gets_no_chips() {
    let groups = vec![group(Provider::Claude, vec![fable()])];
    let rows = limit_switch_rows(&groups, &Settings::default(), &[]);
    assert!(row_of(&rows, Provider::Claude).windows.is_empty());
}

#[test]
fn an_agent_keeps_its_last_chips_until_it_reports_other_windows() {
    let first = vec![group(
        Provider::Codex,
        vec![LimitKind::FiveHour, LimitKind::SevenDay],
    )];
    let mut failing = LimitGroup::new(Provider::Codex, Vec::new());
    failing.problem = Some("codex gave no usage answer in time".to_string());
    let mut settings = Settings::default();
    let mut rows = limit_switch_rows(&first, &settings, &[]);
    settings.agents.toggle_limits("codex");
    let steps = [
        ("switched off", Vec::new(), vec!["codex:5h", "codex:7d"]),
        ("failing", vec![failing], vec!["codex:5h", "codex:7d"]),
        (
            "another plan",
            vec![group(Provider::Codex, vec![LimitKind::Month])],
            vec!["codex:30d"],
        ),
    ];
    for (step, groups, expected) in steps {
        rows = limit_switch_rows(&groups, &settings, &rows);
        assert_eq!(
            row_of(&rows, Provider::Codex).window_ids(),
            expected,
            "{step}"
        );
    }
}
