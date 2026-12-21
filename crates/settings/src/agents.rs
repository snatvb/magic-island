use std::collections::BTreeSet;

use toml::{Table, Value};

use super::Settings;
use super::panel_limits::{strings_in, toggle};
use magic_island_domain::session::Provider;

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AgentSwitches {
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub sessions_off: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub limits_off: BTreeSet<String>,
}

impl AgentSwitches {
    pub fn read(value: &Value) -> AgentSwitches {
        AgentSwitches {
            sessions_off: strings_in(value.get("sessions_off")),
            limits_off: strings_in(value.get("limits_off")),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.sessions_off.is_empty() && self.limits_off.is_empty()
    }

    pub fn sessions_shown(&self, provider: Provider) -> bool {
        !self.sessions_off.contains(provider.key())
    }

    pub fn limits_shown(&self, provider: Provider) -> bool {
        !self.limits_off.contains(provider.key())
    }

    pub fn toggle_sessions(&mut self, key: &str) {
        toggle(&mut self.sessions_off, key);
    }

    pub fn toggle_limits(&mut self, key: &str) {
        toggle(&mut self.limits_off, key);
    }
}

pub fn with_agent_switches(text: &str, switches: &AgentSwitches) -> Option<String> {
    Settings::from_toml(text).ok()?;
    let mut table: Table = toml::from_str(text).ok()?;
    if switches.is_empty() {
        table.remove("agents");
    } else {
        table.insert("agents".to_string(), Value::try_from(switches).ok()?);
    }
    toml::to_string(&table).ok()
}
