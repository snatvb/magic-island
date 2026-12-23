use chrono::{DateTime, Utc};
use magic_island_domain::session::Provider;
use magic_island_island::{IslandSnapshot, LimitBar, LimitGroup, MachineGroup};
use magic_island_settings::{CountedMachines, HiddenLimits};

use crate::{BarView, LimitGroupView};
use magic_island_ui_kit::limit_text::{bar_kind, left_label, limit_label, reset_label};

use super::{limit_tone, model_of, tone_index};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PanelLimits {
    pub groups: Vec<PanelGroup>,
    pub reported: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PanelGroup {
    pub provider: Provider,
    pub machine: Option<String>,
    pub bars: Vec<BarView>,
    pub problem: Option<String>,
}

#[derive(Clone, Copy)]
pub struct LimitOptions<'a> {
    pub hidden: &'a HiddenLimits,
    pub machines: CountedMachines,
}

impl LimitOptions<'_> {
    fn visible(&self, group: MachineGroup) -> Option<MachineGroup> {
        let MachineGroup { machine, mut group } = group;
        let provider = group.provider;
        let machine_shown = machine.is_none() || self.machines == CountedMachines::All;
        if !machine_shown || !self.hidden.agent_shown(provider) {
            return None;
        }
        group
            .bars
            .retain(|bar| self.hidden.bar_shown(provider, &bar.kind));
        let has_content = !group.bars.is_empty() || group.problem.is_some();
        has_content.then_some(MachineGroup { machine, group })
    }
}

#[cfg(test)]
pub fn panel_limits(snapshot: &IslandSnapshot, now: DateTime<Utc>) -> PanelLimits {
    let everything = LimitOptions {
        hidden: &HiddenLimits::default(),
        machines: CountedMachines::All,
    };
    shown_panel_limits(snapshot, now, everything)
}

pub fn shown_panel_limits(
    snapshot: &IslandSnapshot,
    now: DateTime<Utc>,
    options: LimitOptions<'_>,
) -> PanelLimits {
    let mut groups = snapshot.limit_groups_of_all(now);
    groups.retain(|group| is_reported(&group.group));
    let reported = !groups.is_empty();
    let visible = groups
        .into_iter()
        .filter_map(|group| options.visible(group));
    let named = snapshot.tell_machines_apart(visible.collect());
    PanelLimits {
        reported,
        groups: named
            .into_iter()
            .map(|group| panel_group(group, now))
            .collect(),
    }
}

fn is_reported(group: &LimitGroup) -> bool {
    group.plan_bars().next().is_some() || group.problem.is_some()
}

fn panel_group(MachineGroup { machine, group }: MachineGroup, now: DateTime<Utc>) -> PanelGroup {
    PanelGroup {
        provider: group.provider,
        machine,
        bars: group
            .bars
            .iter()
            .map(|bar| bar_view(limit_label(&bar.kind), bar, now))
            .collect(),
        problem: group.problem,
    }
}

fn bar_view(label: String, bar: &LimitBar, now: DateTime<Utc>) -> BarView {
    BarView {
        label: label.into(),
        left: left_label(bar).into(),
        kind: bar_kind(&bar.kind),
        tone: tone_index(limit_tone(
            100.0 - bar.remaining_percent,
            bar.time_left_percent,
        )),
        remaining: bar.remaining_percent as f32,
        time_left: bar.time_left_percent as f32,
        resets: reset_label(bar, now).as_str().into(),
    }
}

pub(super) fn slint_group(group: &PanelGroup) -> LimitGroupView {
    LimitGroupView {
        provider: group.provider.key().into(),
        name: group.provider.name().into(),
        machine: group.machine.clone().unwrap_or_default().into(),
        bars: model_of(&group.bars, Clone::clone),
        problem: group.problem.clone().unwrap_or_default().into(),
        has_problem: group.problem.is_some(),
    }
}
