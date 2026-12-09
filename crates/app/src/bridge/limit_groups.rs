use chrono::{DateTime, Utc};
use magic_island_core::island::{IslandSnapshot, LimitBar, LimitGroup};
use magic_island_core::limits::LimitKind;
use magic_island_core::session::Provider;
use magic_island_core::settings::HiddenLimits;

use crate::{BarView, LimitGroupView};

use super::{format_reset, limit_tone, model_of, shown_left, tone_index};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PanelLimits {
    pub groups: Vec<PanelGroup>,
    pub reported: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PanelGroup {
    pub provider: Provider,
    pub bars: Vec<BarView>,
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
        .filter(|group| group.plan_bars().next().is_some())
        .collect();
    PanelLimits {
        reported: !reported.is_empty(),
        groups: reported
            .into_iter()
            .filter_map(|group| panel_group(group, now, hidden))
            .collect(),
    }
}

fn panel_group(
    group: &LimitGroup,
    now: DateTime<Utc>,
    hidden: &HiddenLimits,
) -> Option<PanelGroup> {
    let bars: Vec<BarView> = group
        .bars
        .iter()
        .filter(|bar| hidden.bar_shown(group.provider, &bar.kind))
        .map(|bar| bar_view(limit_label(&bar.kind), bar, now))
        .collect();
    if bars.is_empty() {
        return None;
    }
    Some(PanelGroup {
        provider: group.provider,
        bars,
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

pub fn left_label(bar: &LimitBar) -> String {
    format!("{}% left", shown_left(100.0 - bar.remaining_percent))
}

pub fn reset_label(bar: &LimitBar, now: DateTime<Utc>) -> String {
    match bar.resets_at {
        Some(resets_at) => format_reset(resets_at - now),
        None => "idle".to_string(),
    }
}

pub(super) fn slint_group(group: &PanelGroup) -> LimitGroupView {
    LimitGroupView {
        provider: group.provider.key().into(),
        name: group.provider.name().into(),
        bars: model_of(&group.bars, Clone::clone),
    }
}

pub fn limit_label(kind: &LimitKind) -> String {
    match kind {
        LimitKind::FiveHour => "5h".to_string(),
        LimitKind::SevenDay => "7d".to_string(),
        LimitKind::SevenDayModel(model) => format!("{} 7d", capitalised(model)),
        LimitKind::Month => "30d".to_string(),
    }
}

pub fn capitalised(name: &str) -> String {
    let mut characters = name.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().collect::<String>() + characters.as_str(),
        None => String::new(),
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
