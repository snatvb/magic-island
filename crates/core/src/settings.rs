use std::collections::BTreeMap;

use crate::pricing::ModelPrice;

pub const DEFAULT_SESSION_FILTERS: [&str; 1] = ["-t3code-claude-title-"];
const RETIRED_SESSION_FILTERS: [&str; 2] = ["-t3code-claude-title-", "--t3-scratch-"];

pub trait Choice: Copy + PartialEq + 'static {
    const ALL: &'static [Self];
    const LABELS: &'static [&'static str];

    fn word(self) -> &'static str;

    fn index(self) -> u8 {
        Self::ALL
            .iter()
            .position(|known| *known == self)
            .unwrap_or_default() as u8
    }

    fn from_index_or(index: u8, fallback: Self) -> Self {
        Self::ALL
            .get(usize::from(index))
            .copied()
            .unwrap_or(fallback)
    }

    fn from_index(index: u8) -> Self
    where
        Self: Default,
    {
        Self::from_index_or(index, Self::default())
    }

    fn of_word(word: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|known| known.word() == word)
    }

    fn read(value: Option<&toml::Value>) -> Option<Self> {
        value.and_then(toml::Value::as_str).and_then(Self::of_word)
    }

    fn label(self) -> &'static str {
        Self::LABELS[usize::from(self.index())]
    }
}

pub fn labels<C: Choice>() -> Vec<String> {
    C::ALL
        .iter()
        .map(|known| known.label().to_string())
        .collect()
}

fn serialize_choice<C: Choice, S: serde::Serializer>(
    value: &C,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(value.word())
}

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ShareRings {
    Off,
    #[default]
    Money,
    Tokens,
}

impl Choice for ShareRings {
    const ALL: &'static [Self] = &[ShareRings::Off, ShareRings::Money, ShareRings::Tokens];
    const LABELS: &'static [&'static str] = &["Off", "$", "Tokens"];

    fn word(self) -> &'static str {
        match self {
            ShareRings::Off => "off",
            ShareRings::Money => "money",
            ShareRings::Tokens => "tokens",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SharePeriod {
    Today,
    #[default]
    Week,
    Month,
}

impl Choice for SharePeriod {
    const ALL: &'static [Self] = &[SharePeriod::Today, SharePeriod::Week, SharePeriod::Month];
    const LABELS: &'static [&'static str] = &["Today", "Week", "30 days"];

    fn word(self) -> &'static str {
        match self {
            SharePeriod::Today => "today",
            SharePeriod::Week => "week",
            SharePeriod::Month => "month",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum LimitRingMode {
    #[default]
    Both,
    FiveHour,
    Week,
    Fuller,
    Off,
}

impl Choice for LimitRingMode {
    const ALL: &'static [Self] = &[
        LimitRingMode::Both,
        LimitRingMode::FiveHour,
        LimitRingMode::Week,
        LimitRingMode::Fuller,
        LimitRingMode::Off,
    ];
    const LABELS: &'static [&'static str] = &["Both", "5 h", "Week", "Fuller", "Off"];

    fn word(self) -> &'static str {
        match self {
            LimitRingMode::Both => "both",
            LimitRingMode::FiveHour => "five_hour",
            LimitRingMode::Week => "week",
            LimitRingMode::Fuller => "fuller",
            LimitRingMode::Off => "off",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum OuterRing {
    #[default]
    FiveHour,
    Week,
}

impl Choice for OuterRing {
    const ALL: &'static [Self] = &[OuterRing::FiveHour, OuterRing::Week];
    const LABELS: &'static [&'static str] = &["5 h", "Week"];

    fn word(self) -> &'static str {
        match self {
            OuterRing::FiveHour => "five_hour",
            OuterRing::Week => "week",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TimeMark {
    Off,
    #[default]
    On,
}

impl Choice for TimeMark {
    const ALL: &'static [Self] = &[TimeMark::Off, TimeMark::On];
    const LABELS: &'static [&'static str] = &["Off", "On"];

    fn word(self) -> &'static str {
        match self {
            TimeMark::Off => "off",
            TimeMark::On => "on",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IslandSpeedMode {
    #[default]
    Throughput,
    Combined,
}

impl Choice for IslandSpeedMode {
    const ALL: &'static [Self] = &[IslandSpeedMode::Throughput, IslandSpeedMode::Combined];
    const LABELS: &'static [&'static str] = &["Throughput", "Combined"];

    fn word(self) -> &'static str {
        match self {
            IslandSpeedMode::Throughput => "throughput",
            IslandSpeedMode::Combined => "combined",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeedWindow {
    S5,
    S15,
    S30,
    M1,
    M2,
    M5,
}

pub const ISLAND_SPEED_DEFAULT: SpeedWindow = SpeedWindow::M1;
pub const ROW_SPEED_DEFAULT: SpeedWindow = SpeedWindow::M5;

impl Choice for SpeedWindow {
    const ALL: &'static [Self] = &[
        SpeedWindow::S5,
        SpeedWindow::S15,
        SpeedWindow::S30,
        SpeedWindow::M1,
        SpeedWindow::M2,
        SpeedWindow::M5,
    ];
    const LABELS: &'static [&'static str] = &["5 s", "15 s", "30 s", "60 s", "2 m", "5 m"];

    fn word(self) -> &'static str {
        match self {
            SpeedWindow::S5 => "5s",
            SpeedWindow::S15 => "15s",
            SpeedWindow::S30 => "30s",
            SpeedWindow::M1 => "60s",
            SpeedWindow::M2 => "2m",
            SpeedWindow::M5 => "5m",
        }
    }
}

impl SpeedWindow {
    pub fn seconds(self) -> i64 {
        match self {
            SpeedWindow::S5 => 5,
            SpeedWindow::S15 => 15,
            SpeedWindow::S30 => 30,
            SpeedWindow::M1 => 60,
            SpeedWindow::M2 => 120,
            SpeedWindow::M5 => 300,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpeedWindows {
    pub island: SpeedWindow,
    pub row: SpeedWindow,
}

impl Default for SpeedWindows {
    fn default() -> SpeedWindows {
        SpeedWindows {
            island: ISLAND_SPEED_DEFAULT,
            row: ROW_SPEED_DEFAULT,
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
