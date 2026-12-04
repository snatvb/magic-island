use std::collections::BTreeMap;

use crate::pricing::ModelPrice;

mod choice;

pub use choice::*;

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
    Snapped { anchor: Anchor },
    Free { x: i32, y: i32 },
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
    pub limit_ring: LimitRingMode,
    #[serde(default, serialize_with = "serialize_choice")]
    pub outer_ring: OuterRing,
    #[serde(default, serialize_with = "serialize_choice")]
    pub time_mark: TimeMark,
    #[serde(default)]
    pub show_speed: bool,
    #[serde(default, serialize_with = "serialize_choice")]
    pub island_speed_mode: IslandSpeedMode,
    #[serde(default, serialize_with = "serialize_choice")]
    pub island_speed_window: SpeedWindow,
    #[serde(default, serialize_with = "serialize_choice")]
    pub row_speed_window: SpeedWindow,
}

#[derive(serde::Deserialize)]
struct RawSettings {
    #[serde(default)]
    position: Position,
    #[serde(default)]
    prices: BTreeMap<String, ModelPrice>,
    #[serde(default = "default_session_filters")]
    session_filters: Vec<String>,
    #[serde(default)]
    share_rings: Option<toml::Value>,
    #[serde(default)]
    share_period: Option<toml::Value>,
    #[serde(default)]
    limit_ring: Option<toml::Value>,
    #[serde(default)]
    outer_ring: Option<toml::Value>,
    #[serde(default)]
    time_mark: Option<toml::Value>,
    #[serde(default)]
    show_speed: Option<toml::Value>,
    #[serde(default)]
    island_speed_mode: Option<toml::Value>,
    #[serde(default)]
    island_speed_window: Option<toml::Value>,
    #[serde(default)]
    pill_speed_window: Option<toml::Value>,
    #[serde(default)]
    row_speed_window: Option<toml::Value>,
}

fn show_speed_flag(value: Option<&toml::Value>) -> bool {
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
            position: raw.position,
            prices: raw.prices,
            session_filters: current_filters(raw.session_filters),
            share_rings,
            share_period,
            limit_ring: LimitRingMode::read(raw.limit_ring.as_ref()).unwrap_or_default(),
            outer_ring: OuterRing::read(raw.outer_ring.as_ref()).unwrap_or_default(),
            time_mark: TimeMark::read(raw.time_mark.as_ref()).unwrap_or_default(),
            show_speed: show_speed_flag(raw.show_speed.as_ref()),
            island_speed_mode: IslandSpeedMode::read(raw.island_speed_mode.as_ref())
                .unwrap_or_default(),
            island_speed_window: SpeedWindow::read(raw.island_speed_window.as_ref())
                .or_else(|| SpeedWindow::read(raw.pill_speed_window.as_ref()))
                .unwrap_or(ISLAND_SPEED_DEFAULT),
            row_speed_window: SpeedWindow::read(raw.row_speed_window.as_ref())
                .unwrap_or(ROW_SPEED_DEFAULT),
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
            limit_ring: LimitRingMode::default(),
            outer_ring: OuterRing::default(),
            time_mark: TimeMark::On,
            show_speed: false,
            island_speed_mode: IslandSpeedMode::default(),
            island_speed_window: ISLAND_SPEED_DEFAULT,
            row_speed_window: ROW_SPEED_DEFAULT,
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

pub struct Stored<C> {
    pub key: &'static str,
    pub retired: &'static [&'static str],
    pub not_saved: &'static str,
    pub field: fn(&mut Settings) -> &mut C,
    pub default: C,
}

pub const SHARE_RINGS: Stored<ShareRings> = Stored {
    key: "share_rings",
    retired: &[],
    not_saved: "the share rings were not saved",
    field: |settings| &mut settings.share_rings,
    default: ShareRings::Money,
};

pub const SHARE_PERIOD: Stored<SharePeriod> = Stored {
    key: "share_period",
    retired: &[],
    not_saved: "the share period was not saved",
    field: |settings| &mut settings.share_period,
    default: SharePeriod::Week,
};

pub const LIMIT_RING: Stored<LimitRingMode> = Stored {
    key: "limit_ring",
    retired: &[],
    not_saved: "the limit ring was not saved",
    field: |settings| &mut settings.limit_ring,
    default: LimitRingMode::Both,
};

pub const OUTER_RING: Stored<OuterRing> = Stored {
    key: "outer_ring",
    retired: &[],
    not_saved: "the outer ring was not saved",
    field: |settings| &mut settings.outer_ring,
    default: OuterRing::FiveHour,
};

pub const TIME_MARK: Stored<TimeMark> = Stored {
    key: "time_mark",
    retired: &[],
    not_saved: "the time mark was not saved",
    field: |settings| &mut settings.time_mark,
    default: TimeMark::On,
};

pub const ISLAND_SPEED_MODE: Stored<IslandSpeedMode> = Stored {
    key: "island_speed_mode",
    retired: &[],
    not_saved: "the island speed mode was not saved",
    field: |settings| &mut settings.island_speed_mode,
    default: IslandSpeedMode::Throughput,
};

pub const ISLAND_SPEED_WINDOW: Stored<SpeedWindow> = Stored {
    key: "island_speed_window",
    retired: &["pill_speed_window"],
    not_saved: "the island speed window was not saved",
    field: |settings| &mut settings.island_speed_window,
    default: ISLAND_SPEED_DEFAULT,
};

pub const ROW_SPEED_WINDOW: Stored<SpeedWindow> = Stored {
    key: "row_speed_window",
    retired: &[],
    not_saved: "the row speed window was not saved",
    field: |settings| &mut settings.row_speed_window,
    default: ROW_SPEED_DEFAULT,
};

pub fn with_position(text: &str, position: &Position) -> Option<String> {
    Settings::from_toml(text).ok()?;
    let mut table: toml::Table = toml::from_str(text).ok()?;
    table.insert(
        "position".to_string(),
        toml::Value::try_from(position).ok()?,
    );
    toml::to_string(&table).ok()
}

pub fn with_share_rings(text: &str, rings: ShareRings, period: SharePeriod) -> Option<String> {
    Settings::from_toml(text).ok()?;
    let mut table: toml::Table = toml::from_str(text).ok()?;
    table.insert(
        SHARE_RINGS.key.to_string(),
        toml::Value::String(rings.word().to_string()),
    );
    table.insert(
        SHARE_PERIOD.key.to_string(),
        toml::Value::String(period.word().to_string()),
    );
    toml::to_string(&table).ok()
}

pub fn with_show_speed(text: &str, show_speed: bool) -> Option<String> {
    Settings::from_toml(text).ok()?;
    let mut table: toml::Table = toml::from_str(text).ok()?;
    table.insert("show_speed".to_string(), toml::Value::Boolean(show_speed));
    toml::to_string(&table).ok()
}

pub fn with_choice<C: Choice>(text: &str, stored: &Stored<C>, value: C) -> Option<String> {
    Settings::from_toml(text).ok()?;
    let mut table: toml::Table = toml::from_str(text).ok()?;
    table.insert(
        stored.key.to_string(),
        toml::Value::String(value.word().to_string()),
    );
    for old in stored.retired {
        table.remove(*old);
    }
    toml::to_string(&table).ok()
}

pub fn with_price_changes(
    text: &str,
    changes: &BTreeMap<String, Option<ModelPrice>>,
) -> Option<String> {
    Settings::from_toml(text).ok()?;
    let mut table: toml::Table = toml::from_str(text).ok()?;
    let mut prices = match table.remove("prices") {
        None => toml::Table::new(),
        Some(toml::Value::Table(prices)) => prices,
        Some(_) => return None,
    };
    for (model, change) in changes {
        match change {
            Some(price) => {
                let kept = match prices.remove(model) {
                    Some(toml::Value::Table(entry)) => Some(entry),
                    _ => None,
                };
                prices.insert(model.clone(), toml::Value::Table(price_entry(price, kept)));
            }
            None => {
                prices.remove(model);
            }
        }
    }
    if !prices.is_empty() {
        table.insert("prices".to_string(), toml::Value::Table(prices));
    }
    toml::to_string(&table).ok()
}

fn price_fields(price: &ModelPrice) -> [(&'static str, f64); 5] {
    [
        ("input", price.input),
        ("output", price.output),
        ("cache_read", price.cache_read),
        ("cache_write_5m", price.cache_write_5m),
        ("cache_write_1h", price.cache_write_1h),
    ]
}

fn price_entry(price: &ModelPrice, kept: Option<toml::Table>) -> toml::Table {
    let mut entry = kept.unwrap_or_default();
    for (key, value) in price_fields(price) {
        entry.insert(key.to_string(), toml::Value::Float(value));
    }
    match price.long_context.as_deref() {
        Some(tier) => {
            let mut tier_table = match entry.remove("long_context") {
                Some(toml::Value::Table(table)) => table,
                _ => toml::Table::new(),
            };
            tier_table.insert(
                "above_prompt_tokens".to_string(),
                toml::Value::Integer(tier.above_prompt_tokens as i64),
            );
            for (key, value) in price_fields(&tier.price) {
                tier_table.insert(key.to_string(), toml::Value::Float(value));
            }
            entry.insert("long_context".to_string(), toml::Value::Table(tier_table));
        }
        None => {
            entry.remove("long_context");
        }
    }
    entry
}

#[cfg(test)]
mod tests;
