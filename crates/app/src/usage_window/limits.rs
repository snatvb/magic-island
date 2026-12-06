use chrono::{DateTime, Utc};
use magic_island_core::island::{LimitBar, LimitGroup};
use magic_island_core::session::Provider;
use slint::SharedString;

use super::limit_name::limit_name;
use super::{UsageHandle, model, state};
use crate::bridge::{LOW_LEFT, bar_kind, format_reset, labelled, shown_left};
use crate::{AppWindow, UsageLimit, UsageLimitGroup};

#[derive(Clone, Default)]
pub struct LimitStrip {
    groups: Vec<StripGroup>,
}

#[derive(Clone)]
struct StripGroup {
    provider: Provider,
    limits: Vec<UsageLimit>,
}

pub fn push_limits(handle: &UsageHandle, groups: &[LimitGroup], now: DateTime<Utc>) {
    let mut shared = handle.lock().unwrap();
    shared.limits = LimitStrip {
        groups: groups.iter().map(|group| strip_group(group, now)).collect(),
    };
    if let Some(window) = shared.window.as_ref().and_then(slint::Weak::upgrade) {
        show_limits(&window, &shared.limits);
    }
}

pub(super) fn show_limits(window: &AppWindow, strip: &LimitStrip) {
    let groups = strip.groups.iter().map(slint_group).collect();
    state(window).set_limit_groups(model(groups));
    state(window).set_limits_labelled(labelled(&strip.groups));
}

fn slint_group(group: &StripGroup) -> UsageLimitGroup {
    UsageLimitGroup {
        provider: group.provider.key().into(),
        name: group.provider.name().into(),
        limits: model(group.limits.clone()),
    }
}

fn strip_group(group: &LimitGroup, now: DateTime<Utc>) -> StripGroup {
    StripGroup {
        provider: group.provider,
        limits: group.bars.iter().map(|bar| limit_row(bar, now)).collect(),
    }
}

fn limit_row(bar: &LimitBar, now: DateTime<Utc>) -> UsageLimit {
    let name = limit_name(&bar.kind);
    let resets = format_reset(bar.resets_at - now);
    let left = shown_left(100.0 - bar.remaining_percent);
    let refill = format!("+{} % in {resets}", 100.0 - left);
    UsageLimit {
        name: SharedString::from(name.as_str()),
        resets: SharedString::from(resets.as_str()),
        left_line: SharedString::from(format!("{left} % left · {refill}").as_str()),
        remaining: bar.remaining_percent as f32,
        time_left: bar.time_left_percent as f32,
        kind: bar_kind(&bar.kind),
        low: left <= LOW_LEFT,
    }
}
