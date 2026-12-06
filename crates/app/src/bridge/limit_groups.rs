use chrono::{DateTime, Utc};
use magic_island_core::island::{IslandSnapshot, LimitBar, LimitGroup};
use magic_island_core::limits::LimitKind;
use magic_island_core::session::Provider;

use crate::{BarView, LimitGroupView};

use super::{LOW_LEFT, format_reset, model_of, shown_left};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PanelLimits {
    pub groups: Vec<PanelGroup>,
    pub labelled: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PanelGroup {
    pub provider: Provider,
    pub bars: Vec<BarView>,
}

pub fn labelled<T>(groups: &[T]) -> bool {
    groups.len() > 1
}

pub fn panel_limits(snapshot: &IslandSnapshot, now: DateTime<Utc>) -> PanelLimits {
    let shown: Vec<&LimitGroup> = snapshot
        .limit_groups
        .iter()
        .filter(|group| group.plan_bars().next().is_some())
        .collect();
    let labelled = labelled(&shown);
    PanelLimits {
        groups: shown
            .into_iter()
            .map(|group| panel_group(group, labelled, now))
            .collect(),
        labelled,
    }
}

fn panel_group(group: &LimitGroup, labelled: bool, now: DateTime<Utc>) -> PanelGroup {
    PanelGroup {
        provider: group.provider,
        bars: group
            .plan_bars()
            .map(|bar| bar_view(bar_label(group.provider, &bar.kind, labelled), bar, now))
            .collect(),
    }
}

fn bar_label(provider: Provider, kind: &LimitKind, labelled: bool) -> String {
    if labelled {
        return limit_label(kind).to_string();
    }
    format!("{} {}", provider.name(), limit_label(kind))
}

fn bar_view(label: String, bar: &LimitBar, now: DateTime<Utc>) -> BarView {
    let left = shown_left(100.0 - bar.remaining_percent);
    BarView {
        label: label.into(),
        left: format!("{left}% left").into(),
        kind: bar_kind(&bar.kind),
        low: left <= LOW_LEFT,
        remaining: bar.remaining_percent as f32,
        time_left: bar.time_left_percent as f32,
        resets: format_reset(bar.resets_at - now).as_str().into(),
    }
}

pub(super) fn slint_group(group: &PanelGroup) -> LimitGroupView {
    LimitGroupView {
        provider: group.provider.key().into(),
        name: group.provider.name().into(),
        bars: model_of(&group.bars, Clone::clone),
    }
}

pub fn limit_label(kind: &LimitKind) -> &'static str {
    match kind {
        LimitKind::FiveHour => "5h",
        LimitKind::SevenDay | LimitKind::SevenDayModel(_) => "7d",
        LimitKind::Month => "30d",
    }
}

pub fn bar_kind(kind: &LimitKind) -> i32 {
    match kind {
        LimitKind::FiveHour => 0,
        LimitKind::SevenDay => 1,
        LimitKind::SevenDayModel(_) => 2,
        LimitKind::Month => 3,
    }
}
