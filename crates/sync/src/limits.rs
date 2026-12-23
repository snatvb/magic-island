use std::collections::BTreeMap;

use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};

use magic_island_domain::limits::{LimitKind, LimitWindow};
use magic_island_domain::session::Provider;
use magic_island_island::{LimitGroup, MachineLimits, kind_of_window_id};

use crate::state::{UnixMillis, known_provider};

#[cfg(test)]
mod tests;

const SAME_RESET: TimeDelta = TimeDelta::minutes(2);

#[derive(Serialize, Deserialize)]
pub(crate) struct LimitsState {
    provider: String,
    #[serde(default)]
    windows: Vec<WindowState>,
}

#[derive(Serialize, Deserialize)]
struct WindowState {
    kind: String,
    used: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    minutes: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    resets: Option<UnixMillis>,
}

pub(crate) fn limits_states(limits: &[MachineLimits]) -> Vec<LimitsState> {
    limits
        .iter()
        .map(|limits| LimitsState {
            provider: limits.provider.key().to_string(),
            windows: limits.windows.iter().map(WindowState::of).collect(),
        })
        .collect()
}

pub(crate) fn known_limits(states: Vec<LimitsState>) -> Vec<MachineLimits> {
    let mut known = BTreeMap::new();
    for state in states {
        if let Some(provider) = known_provider(&state.provider) {
            known
                .entry(provider)
                .or_insert_with(|| known_windows(state.windows));
        }
    }
    known
        .into_iter()
        .filter(|(_, windows)| !windows.is_empty())
        .map(|(provider, windows)| MachineLimits { provider, windows })
        .collect()
}

fn known_windows(states: Vec<WindowState>) -> Vec<LimitWindow> {
    states
        .into_iter()
        .filter_map(WindowState::into_known_window)
        .collect()
}

impl WindowState {
    fn of(window: &LimitWindow) -> WindowState {
        WindowState {
            kind: kind_text(&window.kind),
            used: window.used_percent,
            minutes: Some(window.window_minutes)
                .filter(|minutes| *minutes != window.kind.minutes()),
            resets: window.resets_at.map(UnixMillis::of),
        }
    }

    fn into_known_window(self) -> Option<LimitWindow> {
        let kind = kind_of_window_id(&self.kind)?;
        Some(LimitWindow {
            window_minutes: self
                .minutes
                .filter(|minutes| *minutes > 0)
                .unwrap_or(kind.minutes()),
            kind,
            used_percent: self.used.clamp(0.0, 100.0),
            resets_at: self.resets.map(|instant| instant.0),
        })
    }
}

fn kind_text(kind: &LimitKind) -> String {
    match kind {
        LimitKind::FiveHour => "5h".to_string(),
        LimitKind::SevenDay => "7d".to_string(),
        LimitKind::Month => "30d".to_string(),
        LimitKind::FiveHourModel(model) => format!("5h:{model}"),
        LimitKind::SevenDayModel(model) => format!("7d:{model}"),
        LimitKind::MonthPool(pool) => format!("30d:{pool}"),
    }
}

pub(crate) struct Account {
    provider: Provider,
    resets: Vec<(LimitKind, DateTime<Utc>)>,
    unused: bool,
}

impl Account {
    pub fn of_group(group: &LimitGroup) -> Account {
        let bars = group.bars.iter();
        let resets = bars.filter_map(|bar| Some((bar.kind.clone(), bar.resets_at?)));
        Account {
            provider: group.provider,
            resets: resets.collect(),
            unused: all_unused(group.bars.iter().map(|bar| 100.0 - bar.remaining_percent)),
        }
    }

    pub fn of_limits(limits: &MachineLimits) -> Account {
        let windows = limits.windows.iter();
        let resets = windows.filter_map(|window| Some((window.kind.clone(), window.resets_at?)));
        Account {
            provider: limits.provider,
            resets: resets.collect(),
            unused: all_unused(limits.windows.iter().map(|window| window.used_percent)),
        }
    }

    pub fn is_same(&self, other: &Account) -> bool {
        let both_unused = self.unused && other.unused;
        self.provider == other.provider && (both_unused || self.resets_with(other))
    }

    fn resets_with(&self, other: &Account) -> bool {
        self.resets
            .iter()
            .filter_map(|(kind, at)| Some((kind, *at - other.reset_of(kind)?)))
            .max_by_key(|(kind, _)| (kind.minutes(), is_plan_window(kind), *kind))
            .is_some_and(|(_, apart)| apart.abs() <= SAME_RESET)
    }

    fn reset_of(&self, wanted: &LimitKind) -> Option<DateTime<Utc>> {
        let mut resets = self.resets.iter();
        resets.find(|(kind, _)| kind == wanted).map(|(_, at)| *at)
    }
}

fn all_unused(used_percents: impl Iterator<Item = f64>) -> bool {
    used_percents
        .reduce(f64::max)
        .is_some_and(|most_used| most_used <= 0.0)
}

fn is_plan_window(kind: &LimitKind) -> bool {
    LimitKind::of_plan_window(kind.minutes()).as_ref() == Some(kind)
}
