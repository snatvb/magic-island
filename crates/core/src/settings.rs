use std::collections::BTreeMap;

use crate::period::Period;
use crate::pricing::ModelPrice;

mod choice;
mod rings;
mod stored;

pub use choice::*;
pub use rings::*;
pub use stored::*;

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

impl Position {
    fn read(value: Option<&toml::Value>) -> Position {
        value
            .and_then(|value| value.clone().try_into().ok())
            .unwrap_or_default()
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(from = "RawSettings")]
pub struct Settings {
    #[serde(default)]
    pub position: Position,
    #[serde(default)]
    pub prices: BTreeMap<String, ModelPrice>,
    #[serde(default = "default_session_filters")]
    pub session_filters: Vec<String>,
    #[serde(default, serialize_with = "serialize_choice")]
    pub share_rings: ShareRings,
    #[serde(default, serialize_with = "serialize_choice")]
    pub share_period: SharePeriod,
    #[serde(default, serialize_with = "serialize_choice")]
    pub period: Period,
    #[serde(default, serialize_with = "serialize_choice")]
    pub limit_ring: LimitRingMode,
    #[serde(default, serialize_with = "serialize_choice")]
    pub limits_from: LimitsFrom,
    #[serde(default, serialize_with = "serialize_choice")]
    pub outer_ring: OuterRing,
    #[serde(default, serialize_with = "serialize_choice")]
    pub share_window: ShareWindow,
    #[serde(default, serialize_with = "serialize_choice")]
    pub time_mark: TimeMark,
    #[serde(default)]
    pub show_speed: bool,
    #[serde(default)]
    pub drag_hint_seen: bool,
    #[serde(default, serialize_with = "serialize_choice")]
    pub island_speed_mode: IslandSpeedMode,
    #[serde(default, serialize_with = "serialize_choice")]
    pub island_speed_window: SpeedWindow,
    #[serde(default, serialize_with = "serialize_choice")]
    pub row_speed_window: SpeedWindow,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_optional_choice"
    )]
    pub island_size: Option<IslandSize>,
    #[serde(default, serialize_with = "serialize_choice")]
    pub check_updates: UpdateCheck,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_optional_choice"
    )]
    pub ring_style: Option<RingStyle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ring_colors: Option<RingColors>,
}

#[derive(serde::Deserialize)]
struct RawSettings {
    #[serde(default)]
    position: Option<toml::Value>,
    #[serde(default)]
    prices: BTreeMap<String, ModelPrice>,
    #[serde(default = "default_session_filters")]
    session_filters: Vec<String>,
    #[serde(default)]
    share_rings: Option<toml::Value>,
    #[serde(default)]
    share_period: Option<toml::Value>,
    #[serde(default)]
    period: Option<toml::Value>,
    #[serde(default)]
    limit_ring: Option<toml::Value>,
    #[serde(default)]
    limits_from: Option<toml::Value>,
    #[serde(default)]
    outer_ring: Option<toml::Value>,
    #[serde(default)]
    share_window: Option<toml::Value>,
    #[serde(default)]
    time_mark: Option<toml::Value>,
    #[serde(default)]
    show_speed: Option<toml::Value>,
    #[serde(default)]
    drag_hint_seen: Option<toml::Value>,
    #[serde(default)]
    island_speed_mode: Option<toml::Value>,
    #[serde(default)]
    island_speed_window: Option<toml::Value>,
    #[serde(default)]
    pill_speed_window: Option<toml::Value>,
    #[serde(default)]
    row_speed_window: Option<toml::Value>,
    #[serde(default)]
    island_size: Option<toml::Value>,
    #[serde(default)]
    check_updates: Option<toml::Value>,
    #[serde(default)]
    font: Option<toml::Value>,
    #[serde(default)]
    ring_style: Option<toml::Value>,
    #[serde(default)]
    ring_colors: Option<toml::Value>,
}

fn font_name(value: Option<&toml::Value>) -> Option<String> {
    value
        .and_then(toml::Value::as_str)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
}

fn bool_flag(value: Option<&toml::Value>) -> bool {
    value.and_then(toml::Value::as_bool).unwrap_or(false)
}

fn rings_and_period(
    rings: Option<&toml::Value>,
    period: Option<&toml::Value>,
) -> (ShareRings, SharePeriod) {
    let saved_period = SharePeriod::read(period);
    let period = saved_period.unwrap_or_default();
    match ShareRings::read(rings) {
        Some(rings) => (rings, period),
        None => match SharePeriod::read(rings) {
            Some(moved) => (ShareRings::Money, saved_period.unwrap_or(moved)),
            None => (ShareRings::Money, period),
        },
    }
}

impl From<RawSettings> for Settings {
    fn from(raw: RawSettings) -> Settings {
        let (share_rings, share_period) =
            rings_and_period(raw.share_rings.as_ref(), raw.share_period.as_ref());
        Settings {
            position: Position::read(raw.position.as_ref()),
            prices: raw.prices,
            session_filters: current_filters(raw.session_filters),
            share_rings,
            share_period,
            period: Period::read(raw.period.as_ref()).unwrap_or_default(),
            limit_ring: LimitRingMode::read(raw.limit_ring.as_ref()).unwrap_or_default(),
            limits_from: LimitsFrom::read(raw.limits_from.as_ref()).unwrap_or_default(),
            outer_ring: OuterRing::read(raw.outer_ring.as_ref()).unwrap_or_default(),
            share_window: ShareWindow::read(raw.share_window.as_ref()).unwrap_or_default(),
            time_mark: TimeMark::read(raw.time_mark.as_ref()).unwrap_or_default(),
            show_speed: bool_flag(raw.show_speed.as_ref()),
            drag_hint_seen: bool_flag(raw.drag_hint_seen.as_ref()),
            island_speed_mode: IslandSpeedMode::read(raw.island_speed_mode.as_ref())
                .unwrap_or_default(),
            island_speed_window: SpeedWindow::read(raw.island_speed_window.as_ref())
                .or_else(|| SpeedWindow::read(raw.pill_speed_window.as_ref()))
                .unwrap_or(ISLAND_SPEED_DEFAULT),
            row_speed_window: SpeedWindow::read(raw.row_speed_window.as_ref())
                .unwrap_or(ROW_SPEED_DEFAULT),
            island_size: IslandSize::read(raw.island_size.as_ref()),
            check_updates: UpdateCheck::read(raw.check_updates.as_ref()).unwrap_or_default(),
            font: font_name(raw.font.as_ref()),
            ring_style: RingStyle::read(raw.ring_style.as_ref()),
            ring_colors: RingColors::read(raw.ring_colors.as_ref()),
        }
    }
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
        Settings {
            position: Position::default(),
            prices: BTreeMap::new(),
            session_filters: default_session_filters(),
            share_rings: ShareRings::default(),
            share_period: SharePeriod::default(),
            period: Period::default(),
            limit_ring: LimitRingMode::default(),
            limits_from: LimitsFrom::default(),
            outer_ring: OuterRing::default(),
            share_window: ShareWindow::default(),
            time_mark: TimeMark::On,
            show_speed: false,
            drag_hint_seen: false,
            island_speed_mode: IslandSpeedMode::default(),
            island_speed_window: ISLAND_SPEED_DEFAULT,
            row_speed_window: ROW_SPEED_DEFAULT,
            island_size: None,
            check_updates: UpdateCheck::default(),
            font: None,
            ring_style: None,
            ring_colors: None,
        }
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
        toml::from_str(text).map_err(SettingsError)
    }

    pub fn to_toml(&self) -> String {
        toml::to_string(self).expect("settings always serialize")
    }
}

#[cfg(test)]
mod tests;
