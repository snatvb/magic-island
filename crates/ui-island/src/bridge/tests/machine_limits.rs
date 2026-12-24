use chrono::TimeDelta;

use super::hidden_limits::hiding;
use super::*;
use magic_island_domain::limits::LimitWindow;
use magic_island_island::{LimitGroup, MachineLimits, OtherLimits};
use magic_island_settings::{CountedMachines, HiddenLimits, MACHINES_IN_LIMITS, MachineIcon};

const NOW: &str = "2026-12-23T12:00:00Z";

type Shown<'a> = (Provider, Option<&'a str>, Vec<&'a str>);

pub(super) fn others(machine: &str, provider: Provider, kinds: &[LimitKind]) -> OtherLimits {
    let window = |kind: &LimitKind| LimitWindow {
        kind: kind.clone(),
        used_percent: 25.0,
        window_minutes: kind.minutes(),
        resets_at: Some(utc(NOW) + TimeDelta::hours(1)),
    };
    OtherLimits {
        machine: machine.to_string(),
        icon: MachineIcon::Laptop,
        limits: MachineLimits {
            provider,
            windows: kinds.iter().map(window).collect(),
        },
        repeats: false,
    }
}

pub(super) fn own(provider: Provider, kinds: &[LimitKind]) -> LimitGroup {
    let bars = kinds
        .iter()
        .map(|kind| limit_bar(kind.clone(), 50.0, 50.0, "2026-12-30T00:00:00Z"));
    LimitGroup::new(provider, bars.collect())
}

pub(super) fn seen(
    limit_groups: Vec<LimitGroup>,
    other_limits: Vec<OtherLimits>,
) -> IslandSnapshot {
    IslandSnapshot {
        limit_groups,
        own_machine: Some("work-pc".to_string()),
        other_limits,
        ..snapshot(Collapsed::Idle { usd: Some(0.0) }, LimitRings::default())
    }
}

fn switches(hidden: HiddenLimits, machines: CountedMachines) -> DisplaySwitches {
    let switches = DisplaySwitches::new(SpeedWindowSwitches::default());
    *switches.hidden_limits.borrow_mut() = hidden;
    switches.speed.choices().set(&MACHINES_IN_LIMITS, machines);
    switches
}

fn panel(snapshot: &IslandSnapshot) -> PanelLimits {
    let switches = switches(HiddenLimits::default(), CountedMachines::All);
    switches.expanded(snapshot, utc(NOW)).limits
}

fn groups(limits: &PanelLimits) -> Vec<Shown<'_>> {
    limits
        .groups
        .iter()
        .map(|group| {
            let bars = group.bars.iter().map(|bar| bar.label.as_str()).collect();
            (group.provider, group.machine_name(), bars)
        })
        .collect()
}

#[test]
fn groups_of_others_follow_the_own_ones_and_say_their_machine() {
    use LimitKind::{FiveHour, SevenDay};
    use Provider::{Claude, Codex};
    let mut failed = LimitGroup::new(Claude, Vec::new());
    failed.problem = Some("no answer".to_string());
    for (own_groups, other_limits, expected) in [
        (
            vec![own(Claude, &[FiveHour]), own(Codex, &[FiveHour])],
            vec![others("mac", Claude, &[SevenDay, FiveHour])],
            vec![
                (Claude, None, vec!["5h"]),
                (Codex, None, vec!["5h"]),
                (Claude, Some("mac"), vec!["5h", "7d"]),
            ],
        ),
        (
            vec![own(Claude, &[FiveHour])],
            vec![others("mac", Codex, &[FiveHour])],
            vec![(Claude, None, vec!["5h"]), (Codex, Some("mac"), vec!["5h"])],
        ),
        (
            vec![failed],
            vec![others("mac", Claude, &[FiveHour])],
            vec![(Claude, None, vec![]), (Claude, Some("mac"), vec!["5h"])],
        ),
        (
            Vec::new(),
            vec![
                others("mac", Claude, &[FiveHour]),
                others("nas", Claude, &[FiveHour]),
            ],
            vec![
                (Claude, Some("mac"), vec!["5h"]),
                (Claude, Some("nas"), vec!["5h"]),
            ],
        ),
    ] {
        assert_eq!(groups(&panel(&seen(own_groups, other_limits))), expected);
    }
}

#[test]
fn a_repeated_account_is_not_in_the_panel() {
    let mut repeated = others("mac", Provider::Claude, &[LimitKind::FiveHour]);
    repeated.repeats = true;
    let own_groups = vec![own(Provider::Claude, &[LimitKind::SevenDay])];
    let limits = panel(&seen(own_groups, vec![repeated.clone()]));
    assert_eq!(groups(&limits), [(Provider::Claude, None, vec!["7d"])]);
    assert!(!panel(&seen(Vec::new(), vec![repeated])).reported);
}

#[test]
fn what_the_user_hides_is_hidden_on_every_machine() {
    use LimitKind::{FiveHour, SevenDay};
    use Provider::{Claude, Codex};
    let both = [FiveHour, SevenDay];
    let snapshot = seen(
        vec![own(Claude, &both)],
        vec![others("mac", Claude, &both), others("mac", Codex, &both)],
    );
    for (hidden, expected) in [
        (
            hiding(&["codex"], &["claude:5h"]),
            vec![
                (Claude, None, vec!["7d"]),
                (Claude, Some("mac"), vec!["7d"]),
            ],
        ),
        (
            hiding(&["claude"], &["codex:5h"]),
            vec![(Codex, Some("mac"), vec!["7d"])],
        ),
        (hiding(&["claude"], &["codex:5h", "codex:7d"]), Vec::new()),
    ] {
        let switches = switches(hidden, CountedMachines::All);
        let limits = switches.expanded(&snapshot, utc(NOW)).limits;
        assert_eq!(groups(&limits), expected);
        assert!(limits.reported);
    }
}

#[test]
fn this_machine_only_leaves_the_own_groups_as_they_are_without_sync() {
    let own_groups = vec![own(Provider::Claude, &[LimitKind::FiveHour])];
    let other = vec![others("mac", Provider::Claude, &[LimitKind::FiveHour])];
    let switches = switches(HiddenLimits::default(), CountedMachines::Own);
    let limits = |own, other| switches.expanded(&seen(own, other), utc(NOW)).limits;
    assert_eq!(
        limits(own_groups.clone(), other.clone()),
        limits(own_groups, Vec::new())
    );
    let nothing_own = limits(Vec::new(), other);
    assert_eq!(groups(&nothing_own), []);
    assert!(nothing_own.reported);
}

#[test]
fn limits_are_reported_when_any_machine_reports_a_plan_window() {
    let fable = LimitKind::SevenDayModel("fable".to_string());
    for (other, reported) in [
        (vec![], false),
        (vec![others("mac", Provider::Claude, &[fable])], false),
        (
            vec![others("mac", Provider::Claude, &[LimitKind::FiveHour])],
            true,
        ),
    ] {
        let limits = panel(&seen(Vec::new(), other));
        assert_eq!(limits.reported, reported);
        assert_eq!(limits.groups.len(), usize::from(reported));
    }
}

#[test]
fn the_bars_of_others_move_on_with_the_moment_of_drawing() {
    let snapshot = seen(
        Vec::new(),
        vec![others("mac", Provider::Claude, &[LimitKind::FiveHour])],
    );
    let switches = switches(HiddenLimits::default(), CountedMachines::All);
    let bar_after = |minutes: i64| {
        let now = utc(NOW) + TimeDelta::minutes(minutes);
        switches.expanded(&snapshot, now).limits.groups[0].bars[0].clone()
    };
    let (first, later) = (bar_after(0), bar_after(30));
    assert_eq!((first.time_left, later.time_left), (20.0, 10.0));
    assert_eq!(
        (first.resets.as_str(), later.resets.as_str()),
        ("1h 0m", "30m")
    );
    assert_eq!((first.remaining, first.label.as_str()), (75.0, "5h"));
}
