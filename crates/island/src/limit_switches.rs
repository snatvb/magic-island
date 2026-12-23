use magic_island_domain::limits::LimitKind;
use magic_island_domain::session::Provider;
use magic_island_settings::{HiddenLimits, Settings, full_window_id, window_id};

use super::LimitGroup;

#[cfg(test)]
mod tests;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LimitSwitchRow {
    pub provider: Provider,
    pub on: bool,
    pub windows: Vec<LimitSwitch>,
}

impl LimitSwitchRow {
    pub fn window_ids(&self) -> Vec<&str> {
        self.windows
            .iter()
            .map(|window| window.id.as_str())
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LimitSwitch {
    pub kind: LimitKind,
    pub id: String,
    pub shown: bool,
}

pub fn kind_of_window_id(id: &str) -> Option<LimitKind> {
    match id {
        "5h" => Some(LimitKind::FiveHour),
        "7d" => Some(LimitKind::SevenDay),
        "30d" => Some(LimitKind::Month),
        _ => model_window_kind(id),
    }
}

fn model_window_kind(id: &str) -> Option<LimitKind> {
    if let Some(model) = named_model(id, "5h:") {
        return Some(LimitKind::FiveHourModel(model.to_string()));
    }
    if let Some(pool) = named_model(id, "30d:") {
        return Some(LimitKind::MonthPool(pool.to_string()));
    }
    named_model(id, "7d:").map(|model| LimitKind::SevenDayModel(model.to_string()))
}

fn named_model<'a>(id: &'a str, prefix: &str) -> Option<&'a str> {
    id.strip_prefix(prefix).filter(|model| !model.is_empty())
}

fn provider_of_key(key: &str) -> Option<Provider> {
    Provider::ALL
        .into_iter()
        .find(|provider| provider.key() == key)
}

fn stored_window(full_id: &str) -> Option<(Provider, LimitKind)> {
    let (key, id) = full_id.split_once(':')?;
    Some((provider_of_key(key)?, kind_of_window_id(id)?))
}

fn panel_rank(kind: &LimitKind) -> (u8, String) {
    match kind {
        LimitKind::FiveHour => (0, String::new()),
        LimitKind::SevenDay => (1, String::new()),
        LimitKind::Month => (2, String::new()),
        LimitKind::MonthPool(pool) => (3, pool.to_lowercase()),
        LimitKind::FiveHourModel(model) => (4, model.to_lowercase()),
        LimitKind::SevenDayModel(model) => (5, model.to_lowercase()),
    }
}

pub fn limit_switch_rows(
    groups: &[LimitGroup],
    settings: &Settings,
    last_shown: &[LimitSwitchRow],
) -> Vec<LimitSwitchRow> {
    Provider::ALL
        .into_iter()
        .filter(|provider| provider.has_limits())
        .map(|provider| LimitSwitchRow {
            provider,
            on: settings.agents.limits_shown(provider),
            windows: window_switches(provider, groups, &settings.panel_limits, last_shown),
        })
        .collect()
}

fn window_switches(
    provider: Provider,
    groups: &[LimitGroup],
    hidden: &HiddenLimits,
    last_shown: &[LimitSwitchRow],
) -> Vec<LimitSwitch> {
    let mut kinds = reported_kinds(provider, groups);
    if kinds.is_empty() {
        kinds = last_shown_kinds(provider, last_shown);
    }
    let stored = stored_kinds(provider, hidden, &kinds);
    kinds.extend(stored);
    kinds
        .into_iter()
        .map(|kind| LimitSwitch {
            id: full_window_id(provider, &kind),
            shown: hidden.bar_shown(provider, &kind),
            kind,
        })
        .collect()
}

fn is_listed(group: &LimitGroup) -> bool {
    group.plan_bars().next().is_some() || group.problem.is_some()
}

fn reported_kinds(provider: Provider, groups: &[LimitGroup]) -> Vec<LimitKind> {
    groups
        .iter()
        .filter(|group| group.provider == provider && is_listed(group))
        .flat_map(|group| group.bars.iter().map(|bar| bar.kind.clone()))
        .collect()
}

fn last_shown_kinds(provider: Provider, last_shown: &[LimitSwitchRow]) -> Vec<LimitKind> {
    last_shown
        .iter()
        .filter(|row| row.provider == provider)
        .flat_map(|row| row.windows.iter().map(|window| window.kind.clone()))
        .collect()
}

fn stored_kinds(provider: Provider, hidden: &HiddenLimits, known: &[LimitKind]) -> Vec<LimitKind> {
    let mut stored: Vec<LimitKind> = hidden
        .hidden_windows
        .iter()
        .filter_map(|full_id| stored_window(full_id))
        .filter(|(owner, _)| *owner == provider)
        .map(|(_, kind)| kind)
        .filter(|kind| {
            !known
                .iter()
                .any(|other| window_id(other) == window_id(kind))
        })
        .collect();
    stored.sort_by_key(panel_rank);
    stored
}
