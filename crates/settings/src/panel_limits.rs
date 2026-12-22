use std::collections::BTreeSet;

use toml::{Table, Value};

use super::Settings;
use magic_island_domain::limits::LimitKind;
use magic_island_domain::session::Provider;

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct HiddenLimits {
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub hidden_agents: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub hidden_windows: BTreeSet<String>,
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

    pub fn toggle_window(&mut self, provider: Provider, full_id: &str, agent_windows: &[&str]) {
        if self.hidden_agents.remove(provider.key()) {
            self.hidden_windows
                .extend(agent_windows.iter().map(|id| id.to_string()));
            self.hidden_windows.remove(full_id);
            return;
        }
        toggle(&mut self.hidden_windows, full_id);
        if agent_windows
            .iter()
            .all(|id| self.hidden_windows.contains(*id))
        {
            self.hidden_agents.insert(provider.key().to_string());
        }
    }
}

pub(super) fn toggle(set: &mut BTreeSet<String>, entry: &str) {
    if !set.remove(entry) {
        set.insert(entry.to_string());
    }
}

pub(super) fn strings_in(value: Option<&Value>) -> BTreeSet<String> {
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
        LimitKind::FiveHourModel(model) => format!("5h:{}", model.to_lowercase()),
        LimitKind::SevenDayModel(model) => format!("7d:{}", model.to_lowercase()),
        LimitKind::MonthPool(pool) => format!("30d:{}", pool.to_lowercase()),
    }
}

pub fn full_window_id(provider: Provider, kind: &LimitKind) -> String {
    format!("{}:{}", provider.key(), window_id(kind))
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
