use std::collections::BTreeMap;

use super::{
    AgentSwitches, Choice, HiddenLimits, ISLAND_SPEED_DEFAULT, LimitAlerts, LimitColors,
    ROW_SPEED_DEFAULT, SpeedWindow, SyncSettings,
};
use magic_island_shared::color::Rgb;
use serde::{Deserialize, Deserializer};
use toml::Value;

fn read_value<'de, D, T>(deserializer: D, read: impl FnOnce(&Value) -> T) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Value::deserialize(deserializer)?;
    Ok(read(&value))
}

pub(super) fn lenient_or_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    read_value(deserializer, |value| {
        T::deserialize(value.clone()).unwrap_or_default()
    })
}

pub(super) fn lenient_choice<'de, D, C>(deserializer: D) -> Result<C, D::Error>
where
    D: Deserializer<'de>,
    C: Choice + Default,
{
    read_value(deserializer, |value| {
        C::read(Some(value)).unwrap_or_default()
    })
}

pub(super) fn lenient_optional_choice<'de, D, C>(deserializer: D) -> Result<Option<C>, D::Error>
where
    D: Deserializer<'de>,
    C: Choice,
{
    read_value(deserializer, |value| C::read(Some(value)))
}

pub(super) fn lenient_island_speed_window<'de, D>(deserializer: D) -> Result<SpeedWindow, D::Error>
where
    D: Deserializer<'de>,
{
    read_value(deserializer, |value| {
        SpeedWindow::read(Some(value)).unwrap_or(ISLAND_SPEED_DEFAULT)
    })
}

pub(super) fn lenient_row_speed_window<'de, D>(deserializer: D) -> Result<SpeedWindow, D::Error>
where
    D: Deserializer<'de>,
{
    read_value(deserializer, |value| {
        SpeedWindow::read(Some(value)).unwrap_or(ROW_SPEED_DEFAULT)
    })
}

pub(super) fn lenient_bool<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    read_value(deserializer, |value| value.as_bool().unwrap_or(false))
}

pub(super) fn lenient_font<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    read_value(deserializer, |value| {
        value
            .as_str()
            .filter(|name| !name.is_empty())
            .map(str::to_string)
    })
}

pub(super) fn lenient_model_groups<'de, D>(
    deserializer: D,
) -> Result<BTreeMap<String, Vec<String>>, D::Error>
where
    D: Deserializer<'de>,
{
    read_value(deserializer, |value| {
        let groups = value.as_table().into_iter().flatten();
        groups
            .filter_map(|(name, members)| Some((name.clone(), members.clone().try_into().ok()?)))
            .collect()
    })
}

pub(super) fn lenient_compare_against<'de, D>(
    deserializer: D,
) -> Result<Option<Vec<String>>, D::Error>
where
    D: Deserializer<'de>,
{
    read_value(deserializer, |value| value.clone().try_into().ok())
}

pub(super) fn lenient_limit_colors<'de, D>(deserializer: D) -> Result<Option<LimitColors>, D::Error>
where
    D: Deserializer<'de>,
{
    read_value(deserializer, |value| LimitColors::read(Some(value)))
}

pub(super) fn lenient_rgb<'de, D>(deserializer: D) -> Result<Option<Rgb>, D::Error>
where
    D: Deserializer<'de>,
{
    read_value(deserializer, |value| value.clone().try_into().ok())
}

pub(super) fn lenient_hidden_limits<'de, D>(deserializer: D) -> Result<HiddenLimits, D::Error>
where
    D: Deserializer<'de>,
{
    read_value(deserializer, HiddenLimits::read)
}

pub(super) fn lenient_agent_switches<'de, D>(deserializer: D) -> Result<AgentSwitches, D::Error>
where
    D: Deserializer<'de>,
{
    read_value(deserializer, AgentSwitches::read)
}

pub(super) fn lenient_limit_alerts<'de, D>(deserializer: D) -> Result<LimitAlerts, D::Error>
where
    D: Deserializer<'de>,
{
    read_value(deserializer, LimitAlerts::read)
}

pub(super) fn lenient_sync<'de, D>(deserializer: D) -> Result<SyncSettings, D::Error>
where
    D: Deserializer<'de>,
{
    read_value(deserializer, SyncSettings::read)
}
