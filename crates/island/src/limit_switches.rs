use magic_island_domain::limits::LimitKind;
use magic_island_domain::session::Provider;
use magic_island_settings::{HiddenLimits, full_window_id, window_id};

use super::LimitGroup;

#[cfg(test)]
mod tests;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LimitSwitchRow {
    pub provider: Provider,
    pub shown: bool,
    pub windows: Vec<LimitSwitch>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LimitSwitch {
    pub kind: LimitKind,
    pub id: String,
    pub shown: bool,
}

fn kind_of_window_id(id: &str) -> Option<LimitKind> {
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
        LimitKind::FiveHourModel(model) => (3, model.to_lowercase()),
        LimitKind::SevenDayModel(model) => (4, model.to_lowercase()),
    }
}

pub fn limit_switch_rows(groups: &[LimitGroup], hidden: &HiddenLimits) -> Vec<LimitSwitchRow> {
    Provider::ALL
        .into_iter()
        .filter_map(|provider| switch_row(provider, groups, hidden))
        .collect()
}

fn is_listed(group: &LimitGroup) -> bool {
    group.plan_bars().next().is_some() || group.problem.is_some()
}

fn switch_row(
    provider: Provider,
    groups: &[LimitGroup],
    hidden: &HiddenLimits,
) -> Option<LimitSwitchRow> {
    let listed: Vec<&LimitGroup> = groups
        .iter()
        .filter(|group| group.provider == provider && is_listed(group))
        .collect();
    let mut kinds: Vec<LimitKind> = listed
        .iter()
        .flat_map(|group| group.bars.iter().map(|bar| bar.kind.clone()))
        .collect();
    let mut stored: Vec<LimitKind> = hidden
        .hidden_windows
        .iter()
        .filter_map(|full_id| stored_window(full_id))
        .filter(|(owner, kind)| {
            *owner == provider
                && !kinds
                    .iter()
                    .any(|known| window_id(known) == window_id(kind))
        })
        .map(|(_, kind)| kind)
        .collect();
    stored.sort_by_key(panel_rank);
    kinds.extend(stored);
    let named = hidden.hidden_agents.contains(provider.key());
    if kinds.is_empty() && listed.is_empty() && !named {
        return None;
    }
    Some(LimitSwitchRow {
        provider,
        shown: hidden.agent_shown(provider),
        windows: kinds
            .into_iter()
            .map(|kind| LimitSwitch {
                id: full_window_id(provider, &kind),
                shown: hidden.window_shown(provider, &kind),
                kind,
            })
            .collect(),
    })
}
