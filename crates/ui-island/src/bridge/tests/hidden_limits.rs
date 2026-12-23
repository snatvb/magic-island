use super::*;
use magic_island_island::LimitGroup;
use magic_island_settings::HiddenLimits;

const RESETS: &str = "2026-11-30T00:00:00Z";

fn fable() -> LimitKind {
    LimitKind::SevenDayModel("fable".to_string())
}

fn limits_snapshot(groups: Vec<LimitGroup>) -> IslandSnapshot {
    IslandSnapshot {
        limit_groups: groups,
        ..snapshot(Collapsed::Idle { usd: Some(0.0) }, LimitRings::default())
    }
}

fn claude_and_codex() -> IslandSnapshot {
    limits_snapshot(vec![
        LimitGroup::new(
            Provider::Claude,
            vec![
                limit_bar(LimitKind::FiveHour, 50.0, 50.0, RESETS),
                limit_bar(LimitKind::SevenDay, 50.0, 50.0, RESETS),
                limit_bar(fable(), 50.0, 50.0, RESETS),
            ],
        ),
        LimitGroup::new(
            Provider::Codex,
            vec![
                limit_bar(LimitKind::FiveHour, 50.0, 50.0, RESETS),
                limit_bar(LimitKind::SevenDay, 50.0, 50.0, RESETS),
            ],
        ),
    ])
}

pub(super) fn hiding(agents: &[&str], windows: &[&str]) -> HiddenLimits {
    HiddenLimits {
        hidden_agents: agents.iter().map(|agent| agent.to_string()).collect(),
        hidden_windows: windows.iter().map(|window| window.to_string()).collect(),
    }
}

fn shown(snapshot: &IslandSnapshot, hidden: &HiddenLimits) -> PanelLimits {
    let switches = DisplaySwitches::new(SpeedWindowSwitches::default());
    *switches.hidden_limits.borrow_mut() = hidden.clone();
    switches
        .expanded(snapshot, utc("2026-11-25T06:20:00Z"))
        .limits
}

fn labels(limits: &PanelLimits) -> Vec<(Provider, Vec<String>)> {
    limits
        .groups
        .iter()
        .map(|group| {
            (
                group.provider,
                group.bars.iter().map(|bar| bar.label.to_string()).collect(),
            )
        })
        .collect()
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| item.to_string()).collect()
}

#[test]
fn a_hidden_agent_leaves_the_panel_without_its_group() {
    let limits = shown(&claude_and_codex(), &hiding(&["codex"], &[]));
    assert_eq!(
        labels(&limits),
        [(Provider::Claude, strings(&["5h", "7d", "Fable 7d"]))]
    );
}

#[test]
fn a_hidden_agent_with_a_failed_read_leaves_the_panel_too() {
    let mut failing = LimitGroup::new(Provider::Codex, Vec::new());
    failing.problem = Some("codex gave no usage answer in time".to_string());
    let limits = shown(&limits_snapshot(vec![failing]), &hiding(&["codex"], &[]));
    assert!(limits.groups.is_empty());
    assert!(limits.reported);
}

#[test]
fn a_hidden_window_drops_only_its_bar() {
    let limits = shown(&claude_and_codex(), &hiding(&[], &["claude:7d:fable"]));
    assert_eq!(
        labels(&limits),
        [
            (Provider::Claude, strings(&["5h", "7d"])),
            (Provider::Codex, strings(&["5h", "7d"])),
        ]
    );
}

#[test]
fn a_group_with_every_bar_hidden_leaves_no_empty_header() {
    let limits = shown(&claude_and_codex(), &hiding(&[], &["codex:5h", "codex:7d"]));
    assert_eq!(
        labels(&limits),
        [(Provider::Claude, strings(&["5h", "7d", "Fable 7d"]))]
    );
}

#[test]
fn everything_hidden_is_not_the_same_as_limits_unavailable() {
    let hidden = shown(&claude_and_codex(), &hiding(&["claude", "codex"], &[]));
    assert!(hidden.groups.is_empty());
    assert!(hidden.reported);
    let absent = shown(&limits_snapshot(Vec::new()), &HiddenLimits::default());
    assert!(absent.groups.is_empty());
    assert!(!absent.reported);
}

#[test]
fn a_new_window_missing_from_the_hidden_set_is_shown() {
    let hidden = hiding(&[], &["claude:5h", "claude:7d"]);
    let snapshot = limits_snapshot(vec![LimitGroup::new(
        Provider::Claude,
        vec![
            limit_bar(LimitKind::FiveHour, 50.0, 50.0, RESETS),
            limit_bar(LimitKind::SevenDay, 50.0, 50.0, RESETS),
            limit_bar(LimitKind::Month, 50.0, 50.0, RESETS),
            limit_bar(
                LimitKind::SevenDayModel("opus".to_string()),
                50.0,
                50.0,
                RESETS,
            ),
        ],
    )]);
    assert_eq!(
        labels(&shown(&snapshot, &hidden)),
        [(Provider::Claude, strings(&["30d", "Opus 7d"]))]
    );
}
