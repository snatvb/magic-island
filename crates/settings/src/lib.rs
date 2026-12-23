use std::collections::BTreeMap;

use magic_island_domain::period::Period;
use magic_island_pricing::{CacheReads, PriceOverride};
use magic_island_shared::color::Rgb;
use magic_island_shared::screen::IslandSize;
use magic_island_update::UpdateChannel;

mod agents;
mod choice;
mod lenient;
mod limit_alerts;
mod migrate;
mod panel_limits;
mod rings;
mod shared;
mod stored;
mod sync;

pub use agents::*;
pub use choice::*;
use lenient::*;
pub use limit_alerts::*;
use migrate::migrate;
pub use panel_limits::*;
pub use rings::*;
pub use shared::*;
pub use stored::*;
pub use sync::*;

pub const DEFAULT_SESSION_FILTERS: [&str; 1] = ["-t3code-claude-title-"];
const RETIRED_SESSION_FILTERS: [&str; 2] = ["-t3code-claude-title-", "--t3-scratch-"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Anchor {
    TopLeft,
    #[default]
    TopCenter,
    TopRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "mode", rename_all = "kebab-case")]
pub enum Placement {
    Snapped {
        anchor: Anchor,
    },
    Free {
        x: i32,
        y: i32,
    },
    #[serde(alias = "notch")]
    MenuBar,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Position {
    #[serde(default)]
    pub monitor: Option<String>,
    #[serde(default = "snapped_to_center")]
    pub placement: Placement,
}

fn snapped_to_center() -> Placement {
    Placement::Snapped {
        anchor: Anchor::TopCenter,
    }
}

impl Default for Position {
    fn default() -> Self {
        Position {
            monitor: None,
            placement: snapped_to_center(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Settings {
    #[serde(default, deserialize_with = "lenient_or_default")]
    pub position: Position,
    #[serde(default)]
    pub prices: BTreeMap<String, PriceOverride>,
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        deserialize_with = "lenient_model_groups"
    )]
    pub model_groups: BTreeMap<String, Vec<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_compare_against"
    )]
    pub compare_against: Option<Vec<String>>,
    #[serde(
        default = "default_session_filters",
        deserialize_with = "deserialize_session_filters"
    )]
    pub session_filters: Vec<String>,
    #[serde(
        default,
        deserialize_with = "lenient_choice",
        serialize_with = "serialize_choice"
    )]
    pub share_rings: ShareRings,
    #[serde(
        default,
        deserialize_with = "lenient_choice",
        serialize_with = "serialize_choice"
    )]
    pub share_period: SharePeriod,
    #[serde(
        default,
        deserialize_with = "lenient_choice",
        serialize_with = "serialize_choice"
    )]
    pub ring_cache_reads: CacheReads,
    #[serde(
        default,
        deserialize_with = "lenient_choice",
        serialize_with = "serialize_choice"
    )]
    pub period: Period,
    #[serde(
        default,
        deserialize_with = "lenient_choice",
        serialize_with = "serialize_choice"
    )]
    pub limit_ring: LimitRingMode,
    #[serde(
        default,
        deserialize_with = "lenient_choice",
        serialize_with = "serialize_choice"
    )]
    pub limits_from: LimitsFrom,
    #[serde(
        default,
        deserialize_with = "lenient_choice",
        serialize_with = "serialize_choice"
    )]
    pub grok_name: GrokName,
    #[serde(
        default,
        deserialize_with = "lenient_choice",
        serialize_with = "serialize_choice"
    )]
    pub outer_ring: OuterRing,
    #[serde(
        default,
        deserialize_with = "lenient_choice",
        serialize_with = "serialize_choice"
    )]
    pub share_window: ShareWindow,
    #[serde(
        default,
        deserialize_with = "lenient_choice",
        serialize_with = "serialize_choice"
    )]
    pub time_mark: TimeMark,
    #[serde(default, deserialize_with = "lenient_bool")]
    pub show_speed: bool,
    #[serde(default, deserialize_with = "lenient_bool")]
    pub drag_hint_seen: bool,
    #[serde(
        default,
        deserialize_with = "lenient_choice",
        serialize_with = "serialize_choice"
    )]
    pub island_speed_mode: IslandSpeedMode,
    #[serde(
        default = "default_island_speed_window",
        deserialize_with = "lenient_island_speed_window",
        serialize_with = "serialize_choice"
    )]
    pub island_speed_window: SpeedWindow,
    #[serde(
        default = "default_row_speed_window",
        deserialize_with = "lenient_row_speed_window",
        serialize_with = "serialize_choice"
    )]
    pub row_speed_window: SpeedWindow,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_optional_choice",
        serialize_with = "serialize_optional_choice"
    )]
    pub island_size: Option<IslandSize>,
    #[serde(
        default,
        deserialize_with = "lenient_choice",
        serialize_with = "serialize_choice"
    )]
    pub check_updates: UpdateCheck,
    #[serde(
        default,
        deserialize_with = "lenient_choice",
        serialize_with = "serialize_choice"
    )]
    pub update_channel: UpdateChannel,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_font"
    )]
    pub font: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_optional_choice",
        serialize_with = "serialize_optional_choice"
    )]
    pub ring_style: Option<RingStyle>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_limit_colors"
    )]
    pub limit_colors: Option<LimitColors>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_rgb"
    )]
    pub overrun_color: Option<Rgb>,
    #[serde(
        default,
        skip_serializing_if = "HiddenLimits::is_empty",
        deserialize_with = "lenient_hidden_limits"
    )]
    pub panel_limits: HiddenLimits,
    #[serde(
        default,
        skip_serializing_if = "AgentSwitches::is_empty",
        deserialize_with = "lenient_agent_switches"
    )]
    pub agents: AgentSwitches,
    #[serde(
        default,
        skip_serializing_if = "LimitAlerts::is_default",
        deserialize_with = "lenient_limit_alerts"
    )]
    pub limit_alerts: LimitAlerts,
    #[serde(
        default,
        skip_serializing_if = "is_default",
        deserialize_with = "lenient_sync"
    )]
    pub sync: SyncSettings,
    #[serde(
        default,
        deserialize_with = "lenient_choice",
        serialize_with = "serialize_choice"
    )]
    pub machines_in_island: CountedMachines,
    #[serde(
        default,
        deserialize_with = "lenient_choice",
        serialize_with = "serialize_choice"
    )]
    pub machines_in_rows: CountedMachines,
    #[serde(
        default,
        deserialize_with = "lenient_choice",
        serialize_with = "serialize_choice"
    )]
    pub machines_in_totals: CountedMachines,
    #[serde(
        default,
        deserialize_with = "lenient_choice",
        serialize_with = "serialize_choice"
    )]
    pub machines_in_limits: CountedMachines,
    #[serde(
        default,
        deserialize_with = "lenient_choice",
        serialize_with = "serialize_choice"
    )]
    pub machines_look: MachinesLook,
    #[serde(default, skip_serializing_if = "is_false")]
    pub cache_zero_migrated: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

fn deserialize_session_filters<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    <Vec<String> as serde::Deserialize>::deserialize(deserializer).map(current_filters)
}

fn default_island_speed_window() -> SpeedWindow {
    ISLAND_SPEED_DEFAULT
}

fn default_row_speed_window() -> SpeedWindow {
    ROW_SPEED_DEFAULT
}

fn current_filters(stored: Vec<String>) -> Vec<String> {
    if stored == RETIRED_SESSION_FILTERS {
        default_session_filters()
    } else {
        stored
    }
}

fn default_session_filters() -> Vec<String> {
    DEFAULT_SESSION_FILTERS
        .iter()
        .map(|filter| filter.to_string())
        .collect()
}

impl Default for Settings {
    fn default() -> Self {
        Settings::from_toml("").expect("an empty settings file always reads")
    }
}

#[derive(Debug)]
pub struct SettingsError(toml::de::Error);

impl std::fmt::Display for SettingsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "settings.toml is invalid: {}", self.0)
    }
}

impl std::error::Error for SettingsError {}

impl Settings {
    pub fn from_toml(text: &str) -> Result<Settings, SettingsError> {
        let mut table: toml::Table = toml::from_str(text).map_err(SettingsError)?;
        migrate(&mut table);
        toml::Value::Table(table).try_into().map_err(SettingsError)
    }

    pub fn to_toml(&self) -> String {
        toml::to_string(self).expect("settings always serialize")
    }
}

#[cfg(test)]
mod tests;
