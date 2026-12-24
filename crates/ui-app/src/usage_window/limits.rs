use chrono::{DateTime, Utc};
use magic_island_domain::session::Provider;
use magic_island_island::{IslandSnapshot, LimitBar, LimitGroup, MachineGroup, OtherLimits};
use magic_island_settings::{Choice, MachineIcon, is_same_machine};
use slint::SharedString;

use super::limit_grid::{Line, Size, packed};
use super::limit_name::limit_name;
use super::machines::{ChosenMachine, Machine, Machines};
use super::{UsageHandle, model, state};
use crate::{AppWindow, UsageLimit, UsageLimitGroup, UsageLimitLine, UsageLimitStack};
use magic_island_ui_kit::limit_text::{bar_kind, reset_label};
use magic_island_ui_kit::ring::{limit_tone, shown_left, tone_index};

#[derive(Default)]
pub struct LimitStrip {
    all: Vec<StripGroup>,
    own: Vec<StripGroup>,
    others: Vec<StripGroup>,
}

#[derive(Clone)]
enum StripMachine {
    Own { name: String },
    Other(Machine),
}

impl StripMachine {
    fn of_name(name: String, others: &[OtherLimits]) -> StripMachine {
        match others.iter().find(|other| other.machine == name) {
            Some(other) => StripMachine::Other(Machine {
                name,
                icon: other.icon,
            }),
            None => StripMachine::Own { name },
        }
    }

    fn name(&self) -> &str {
        match self {
            StripMachine::Own { name } => name,
            StripMachine::Other(machine) => &machine.name,
        }
    }

    fn icon(&self, own: MachineIcon) -> MachineIcon {
        match self {
            StripMachine::Own { .. } => own,
            StripMachine::Other(machine) => machine.icon,
        }
    }
}

#[derive(Clone)]
struct StripGroup {
    provider: Provider,
    machine: Option<StripMachine>,
    limits: Vec<UsageLimit>,
    problem: Option<String>,
}

const LIMIT_COLUMNS: usize = 3;
const SQUARE_SIDE: usize = 2;
const SQUARE_LIMITS: usize = SQUARE_SIDE * SQUARE_SIDE;

impl StripGroup {
    fn span(&self) -> usize {
        match (&self.problem, self.limits.len()) {
            (Some(_), _) => LIMIT_COLUMNS,
            (None, SQUARE_LIMITS) => SQUARE_SIDE,
            (None, limits) => limits.min(LIMIT_COLUMNS),
        }
    }

    fn size(&self) -> Size {
        let columns = self.span();
        Size {
            columns,
            rows: self.limits.len().div_ceil(columns.max(1)).max(1),
        }
    }
}

pub fn push_limits(handle: &UsageHandle, groups: &[LimitGroup], now: DateTime<Utc>) {
    let own = strip_groups(groups.iter().map(MachineGroup::own), &[], now);
    let strip = LimitStrip {
        all: own.clone(),
        own,
        others: Vec::new(),
    };
    push_strip(handle, strip);
}

pub fn push_limits_of_all(handle: &UsageHandle, snapshot: &IslandSnapshot, now: DateTime<Utc>) {
    let groups = snapshot.tell_machines_apart(snapshot.limit_groups_of_all(now));
    let own = snapshot.limit_groups.iter().map(MachineGroup::own);
    let told = &snapshot.other_limits;
    let others = told.iter().map(|other| MachineGroup {
        machine: Some(other.machine.clone()),
        group: other.limits.group(now),
    });
    let strip = LimitStrip {
        all: agents_together(strip_groups(groups, told, now)),
        own: strip_groups(own, told, now),
        others: strip_groups(others, told, now),
    };
    push_strip(handle, strip);
}

fn strip_groups(
    groups: impl IntoIterator<Item = MachineGroup>,
    others: &[OtherLimits],
    now: DateTime<Utc>,
) -> Vec<StripGroup> {
    let groups = groups.into_iter();
    groups
        .map(|group| strip_group(group, others, now))
        .collect()
}

fn agents_together(mut groups: Vec<StripGroup>) -> Vec<StripGroup> {
    let met: Vec<Provider> = groups.iter().map(|group| group.provider).collect();
    groups.sort_by_key(|group| met.iter().position(|provider| *provider == group.provider));
    groups
}

fn push_strip(handle: &UsageHandle, strip: LimitStrip) {
    let mut shared = handle.lock().unwrap();
    shared.limits = strip;
    if let Some(window) = shared.window.as_ref().and_then(slint::Weak::upgrade) {
        shared.show_limits(&window);
    }
}

pub(super) fn show_limits(window: &AppWindow, strip: &LimitStrip, machines: &Machines) {
    let groups = strip.groups_of(&machines.chosen());
    let lines = packed(&groups, LIMIT_COLUMNS, StripGroup::size);
    let shown_line = |line: &Line<StripGroup>| slint_line(line, machines.own_icon());
    state(window).set_limit_columns(count(LIMIT_COLUMNS));
    state(window).set_limit_lines(model(lines.iter().map(shown_line).collect()));
}

fn slint_line(line: &Line<StripGroup>, own_icon: MachineIcon) -> UsageLimitLine {
    let shown_stack = |stack: &Vec<&StripGroup>| {
        let groups = stack.iter().map(|group| slint_group(group, own_icon));
        UsageLimitStack {
            groups: model(groups.collect()),
        }
    };
    UsageLimitLine {
        stacks: model(line.iter().map(shown_stack).collect()),
        has_agents_below: line.iter().any(|stack| stack.len() > 1),
    }
}

impl LimitStrip {
    fn groups_of(&self, chosen: &ChosenMachine) -> Vec<StripGroup> {
        let name = match chosen {
            ChosenMachine::All => return self.all.clone(),
            ChosenMachine::Own => return self.own.clone(),
            ChosenMachine::Other(name) => name,
        };
        let is_chosen = |machine: &StripMachine| is_same_machine(machine.name(), name);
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

fn count(cells: usize) -> i32 {
    i32::try_from(cells).unwrap_or(i32::MAX)
}

fn slint_group(group: &StripGroup, own_icon: MachineIcon) -> UsageLimitGroup {
    let machine = group.machine.as_ref();
    let machine_name = machine.map(StripMachine::name);
    let machine_icon = machine.map(|machine| machine.icon(own_icon).word());
    UsageLimitGroup {
        provider: group.provider.key().into(),
        name: group.provider.name().into(),
        machine: machine_name.unwrap_or_default().into(),
        machine_icon: machine_icon.unwrap_or_default().into(),
        span: count(group.span()),
        limits: model(group.limits.clone()),
        problem: group.problem.clone().unwrap_or_default().into(),
        has_problem: group.problem.is_some(),
    }
}

fn strip_group(
    MachineGroup { machine, group }: MachineGroup,
    others: &[OtherLimits],
    now: DateTime<Utc>,
) -> StripGroup {
    StripGroup {
        provider: group.provider,
        machine: machine.map(|name| StripMachine::of_name(name, others)),
        limits: group.bars.iter().map(|bar| limit_row(bar, now)).collect(),
        problem: group.problem,
    }
}

fn limit_row(bar: &LimitBar, now: DateTime<Utc>) -> UsageLimit {
    let name = limit_name(&bar.kind);
    let resets = reset_label(bar, now);
    let left = shown_left(100.0 - bar.remaining_percent);
    UsageLimit {
        name: SharedString::from(name.as_str()),
        resets: SharedString::from(resets.as_str()),
        left: slint::format!("{left} %"),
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
    fn a_window_that_has_not_started_is_idle() {
        let now = DateTime::parse_from_rfc3339("2026-12-07T18:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        for (resets_at, resets) in [(Some(now + TimeDelta::hours(2)), "2h 0m"), (None, "idle")] {
            let bar = LimitBar {
                kind: LimitKind::FiveHour,
                remaining_percent: 60.0,
                time_left_percent: 100.0,
                verdict: PaceVerdict::OnTrack,
                resets_at,
            };
            assert_eq!(limit_row(&bar, now).resets, resets);
        }
    }
}
