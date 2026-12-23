use chrono::{DateTime, Utc};
use magic_island_domain::session::Provider;
use magic_island_island::{IslandSnapshot, LimitBar, LimitGroup, MachineGroup};
use magic_island_settings::is_same_machine;
use slint::SharedString;

use super::limit_name::limit_name;
use super::machines::ChosenMachine;
use super::{UsageHandle, model, state};
use crate::{AppWindow, UsageLimit, UsageLimitGroup};
use magic_island_ui_kit::limit_text::{bar_kind, reset_label};
use magic_island_ui_kit::ring::{limit_tone, shown_left, tone_index};

#[derive(Default)]
pub struct LimitStrip {
    all: Vec<StripGroup>,
    own: Vec<StripGroup>,
    others: Vec<StripGroup>,
}

#[derive(Clone)]
struct StripGroup {
    provider: Provider,
    machine: Option<String>,
    limits: Vec<UsageLimit>,
    problem: Option<String>,
}

pub fn push_limits(handle: &UsageHandle, groups: &[LimitGroup], now: DateTime<Utc>) {
    let own = strip_groups(groups.iter().map(MachineGroup::own), now);
    let strip = LimitStrip {
        all: own.clone(),
        own,
        others: Vec::new(),
    };
    push_strip(handle, strip);
}

pub fn push_limits_of_all(handle: &UsageHandle, snapshot: &IslandSnapshot, now: DateTime<Utc>) {
    let groups = snapshot.tell_machines_apart(snapshot.limit_groups_of_all(now));
    let others = snapshot.other_limits.iter().map(|other| MachineGroup {
        machine: Some(other.machine.clone()),
        group: other.limits.group(now),
    });
    let strip = LimitStrip {
        all: strip_groups(groups, now),
        own: strip_groups(snapshot.limit_groups.iter().map(MachineGroup::own), now),
        others: strip_groups(others, now),
    };
    push_strip(handle, strip);
}

fn strip_groups(
    groups: impl IntoIterator<Item = MachineGroup>,
    now: DateTime<Utc>,
) -> Vec<StripGroup> {
    let groups = groups.into_iter().map(|group| strip_group(group, now));
    groups.collect()
}

fn push_strip(handle: &UsageHandle, strip: LimitStrip) {
    let mut shared = handle.lock().unwrap();
    shared.limits = strip;
    if let Some(window) = shared.window.as_ref().and_then(slint::Weak::upgrade) {
        shared.show_limits(&window);
    }
}

const FEWEST_LIMIT_COLUMNS: usize = 3;

pub(super) fn show_limits(window: &AppWindow, strip: &LimitStrip, chosen: &ChosenMachine) {
    let groups = strip.groups_of(chosen);
    state(window).set_limit_columns(columns(&groups));
    state(window).set_limit_groups(model(groups.iter().map(slint_group).collect()));
}

impl LimitStrip {
    fn groups_of(&self, chosen: &ChosenMachine) -> Vec<StripGroup> {
        let name = match chosen {
            ChosenMachine::All => return self.all.clone(),
            ChosenMachine::Own => return self.own.clone(),
            ChosenMachine::Other(name) => name,
        };
        let is_chosen = |machine: &String| is_same_machine(machine, name);
        let of_it = self.others.iter();
        of_it
            .filter(|group| group.machine.as_ref().is_some_and(is_chosen))
            .map(|group| StripGroup {
                machine: None,
                ..group.clone()
            })
            .collect()
    }
}

fn columns(groups: &[StripGroup]) -> i32 {
    let widest = groups
        .iter()
        .map(|group| group.limits.len())
        .max()
        .unwrap_or_default();
    i32::try_from(widest.max(FEWEST_LIMIT_COLUMNS)).unwrap_or(i32::MAX)
}

fn slint_group(group: &StripGroup) -> UsageLimitGroup {
    UsageLimitGroup {
        provider: group.provider.key().into(),
        name: group.provider.name().into(),
        machine: group.machine.clone().unwrap_or_default().into(),
        limits: model(group.limits.clone()),
        problem: group.problem.clone().unwrap_or_default().into(),
        has_problem: group.problem.is_some(),
    }
}

fn strip_group(MachineGroup { machine, group }: MachineGroup, now: DateTime<Utc>) -> StripGroup {
    StripGroup {
        provider: group.provider,
        machine,
        limits: group.bars.iter().map(|bar| limit_row(bar, now)).collect(),
        problem: group.problem,
    }
}

fn limit_row(bar: &LimitBar, now: DateTime<Utc>) -> UsageLimit {
    let name = limit_name(&bar.kind);
    let resets = reset_label(bar, now);
    let left = shown_left(100.0 - bar.remaining_percent);
    let left_line = match bar.resets_at {
        Some(_) => format!("{left} % left · +{} % in {resets}", 100.0 - left),
        None => format!("{left} % left"),
    };
    UsageLimit {
        name: SharedString::from(name.as_str()),
        resets: SharedString::from(resets.as_str()),
        left_line: SharedString::from(left_line.as_str()),
        remaining: bar.remaining_percent as f32,
        time_left: bar.time_left_percent as f32,
        kind: bar_kind(&bar.kind),
        tone: tone_index(limit_tone(
            100.0 - bar.remaining_percent,
            bar.time_left_percent,
        )),
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeDelta;
    use magic_island_domain::limits::{LimitKind, PaceVerdict};

    use super::*;

    #[test]
    fn a_window_that_has_not_started_shows_no_refill() {
        let now = DateTime::parse_from_rfc3339("2026-12-07T18:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let rows = [
            (
                Some(now + TimeDelta::hours(2)),
                60.0,
                "2h 0m",
                "60 % left · +40 % in 2h 0m",
            ),
            (None, 100.0, "idle", "100 % left"),
        ];
        for (resets_at, remaining_percent, resets, left_line) in rows {
            let bar = LimitBar {
                kind: LimitKind::FiveHour,
                remaining_percent,
                time_left_percent: 100.0,
                verdict: PaceVerdict::OnTrack,
                resets_at,
            };
            let row = limit_row(&bar, now);
            assert_eq!(row.resets.as_str(), resets);
            assert_eq!(row.left_line.as_str(), left_line);
        }
    }
}
