use chrono::{DateTime, Utc};
use magic_island_domain::session::Provider;
use magic_island_island::{IslandSnapshot, LimitBar, LimitGroup};
use magic_island_settings::HiddenLimits;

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
    pub bars: Vec<BarView>,
    pub problem: Option<String>,
}

#[cfg(test)]
pub fn panel_limits(snapshot: &IslandSnapshot, now: DateTime<Utc>) -> PanelLimits {
    shown_panel_limits(snapshot, now, &HiddenLimits::default())
}

pub fn shown_panel_limits(
    snapshot: &IslandSnapshot,
    now: DateTime<Utc>,
    hidden: &HiddenLimits,
) -> PanelLimits {
    let reported: Vec<&LimitGroup> = snapshot
        .limit_groups
        .iter()
        .filter(|group| is_reported(group))
        .collect();
    PanelLimits {
        reported: !reported.is_empty(),
        groups: reported
            .into_iter()
            .filter_map(|group| panel_group(group, now, hidden))
            .collect(),
    }
}

fn is_reported(group: &LimitGroup) -> bool {
    group.plan_bars().next().is_some() || group.problem.is_some()
}

fn panel_group(
    group: &LimitGroup,
    now: DateTime<Utc>,
    hidden: &HiddenLimits,
) -> Option<PanelGroup> {
    if !hidden.agent_shown(group.provider) {
        return None;
    }
    let bars: Vec<BarView> = group
        .bars
        .iter()
        .filter(|bar| hidden.bar_shown(group.provider, &bar.kind))
        .map(|bar| bar_view(limit_label(&bar.kind), bar, now))
        .collect();
    if bars.is_empty() && group.problem.is_none() {
        return None;
    }
    Some(PanelGroup {
        provider: group.provider,
        bars,
        problem: group.problem.clone(),
    })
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
        bars: model_of(&group.bars, Clone::clone),
        problem: group.problem.clone().unwrap_or_default().into(),
        has_problem: group.problem.is_some(),
    }
}
