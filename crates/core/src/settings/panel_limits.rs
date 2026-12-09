use std::collections::BTreeSet;

use toml::{Table, Value};

use super::Settings;
use crate::island::LimitGroup;
use crate::limits::LimitKind;
use crate::session::Provider;

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct HiddenLimits {
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub hidden_agents: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub hidden_windows: BTreeSet<String>,
}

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

impl HiddenLimits {
    pub fn read(value: &Value) -> HiddenLimits {
        HiddenLimits {
            hidden_agents: strings_in(value.get("hidden_agents")),
            hidden_windows: strings_in(value.get("hidden_windows")),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.hidden_agents.is_empty() && self.hidden_windows.is_empty()
    }

    pub fn agent_shown(&self, provider: Provider) -> bool {
        !self.hidden_agents.contains(provider.key())
    }

    pub fn window_shown(&self, provider: Provider, kind: &LimitKind) -> bool {
        !self
            .hidden_windows
            .contains(&full_window_id(provider, kind))
    }

    pub fn bar_shown(&self, provider: Provider, kind: &LimitKind) -> bool {
        self.agent_shown(provider) && self.window_shown(provider, kind)
    }

    pub fn toggle_agent(&mut self, key: &str) {
        toggle(&mut self.hidden_agents, key);
    }

    pub fn toggle_window(&mut self, full_id: &str) {
        toggle(&mut self.hidden_windows, full_id);
    }
}

fn toggle(set: &mut BTreeSet<String>, entry: &str) {
    if !set.remove(entry) {
        set.insert(entry.to_string());
    }
}

fn strings_in(value: Option<&Value>) -> BTreeSet<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_lowercase)
                .collect()
        })
        .unwrap_or_default()
}

pub fn window_id(kind: &LimitKind) -> String {
    match kind {
        LimitKind::FiveHour => "5h".to_string(),
        LimitKind::SevenDay => "7d".to_string(),
        LimitKind::Month => "30d".to_string(),
        LimitKind::SevenDayModel(model) => format!("7d:{}", model.to_lowercase()),
    }
}

pub fn full_window_id(provider: Provider, kind: &LimitKind) -> String {
    format!("{}:{}", provider.key(), window_id(kind))
}

fn kind_of_window_id(id: &str) -> Option<LimitKind> {
    match id {
        "5h" => Some(LimitKind::FiveHour),
        "7d" => Some(LimitKind::SevenDay),
        "30d" => Some(LimitKind::Month),
        _ => id
            .strip_prefix("7d:")
            .filter(|model| !model.is_empty())
            .map(|model| LimitKind::SevenDayModel(model.to_string())),
    }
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
        LimitKind::SevenDayModel(model) => (3, model.to_lowercase()),
    }
}

pub fn limit_switch_rows(groups: &[LimitGroup], hidden: &HiddenLimits) -> Vec<LimitSwitchRow> {
    Provider::ALL
        .into_iter()
        .filter_map(|provider| switch_row(provider, groups, hidden))
        .collect()
}

fn switch_row(
    provider: Provider,
    groups: &[LimitGroup],
    hidden: &HiddenLimits,
) -> Option<LimitSwitchRow> {
    let mut kinds: Vec<LimitKind> = groups
        .iter()
        .filter(|group| group.provider == provider && group.plan_bars().next().is_some())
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
    if kinds.is_empty() && !named {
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

pub fn with_panel_limits(text: &str, hidden: &HiddenLimits) -> Option<String> {
    Settings::from_toml(text).ok()?;
    let mut table: Table = toml::from_str(text).ok()?;
    if hidden.is_empty() {
        table.remove("panel_limits");
    } else {
        table.insert("panel_limits".to_string(), Value::try_from(hidden).ok()?);
    }
    toml::to_string(&table).ok()
}
