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
mod tests {
    use super::*;
    use crate::pricing::Tier;

    fn price(
        input: f64,
        output: f64,
        cache_read: f64,
        cache_write_5m: f64,
        cache_write_1h: f64,
    ) -> ModelPrice {
        ModelPrice {
            input,
            output,
            cache_read,
            cache_write_5m,
            cache_write_1h,
            long_context: None,
        }
    }

    fn long_tier() -> Box<Tier> {
        Box::new(Tier {
            above_prompt_tokens: 200_000,
            price: price(3.0, 9.0, 0.3, 3.75, 6.0),
        })
    }

    fn tiered_price() -> ModelPrice {
        ModelPrice {
            long_context: Some(long_tier()),
            ..price(1.0, 2.0, 0.1, 1.25, 2.0)
        }
    }

    fn sample() -> Settings {
        Settings {
            position: Position {
                monitor: Some("\\\\.\\DISPLAY2".to_string()),
                placement: Placement::Snapped {
                    anchor: Anchor::TopCenter,
                },
            },
            prices: BTreeMap::from([(
                "qwen3.8-flash-next".to_string(),
                price(0.5, 2.0, 0.05, 0.0, 0.0),
            )]),
            session_filters: DEFAULT_SESSION_FILTERS
                .iter()
                .map(|filter| filter.to_string())
                .collect(),
            share_rings: ShareRings::Money,
            share_period: SharePeriod::Week,
            limit_ring: LimitRingMode::Both,
            outer_ring: OuterRing::FiveHour,
            time_mark: TimeMark::On,
            show_speed: false,
            island_speed_mode: IslandSpeedMode::Throughput,
            island_speed_window: SpeedWindow::M1,
            row_speed_window: SpeedWindow::M5,
        }
    }

    const SAMPLE_TOML: &str = r#"session_filters = ["-t3code-claude-title-", "--t3-scratch-"]

[position]
monitor = "\\\\.\\DISPLAY2"

[position.placement]
mode = "snapped"
anchor = "top-center"

[prices."qwen3.8-flash-next"]
input = 0.5
output = 2.0
cache_read = 0.05
cache_write_5m = 0.0
cache_write_1h = 0.0
"#;

    #[test]
    fn empty_file_is_default() {
        assert_eq!(Settings::from_toml("").unwrap(), Settings::default());
    }

    #[test]
    fn defaults_are_primary_monitor_snapped_top_center_with_builtin_filters() {
        let settings = Settings::default();
        assert_eq!(settings.position.monitor, None);
        assert_eq!(
            settings.position.placement,
            Placement::Snapped {
                anchor: Anchor::TopCenter
            }
        );
        assert!(settings.prices.is_empty());
        assert_eq!(settings.session_filters, vec!["-t3code-claude-title-"]);
    }

    #[test]
    fn the_retired_default_filters_lose_the_scratch_folder_and_a_custom_list_stays() {
        let retired =
            Settings::from_toml(r#"session_filters = ["-t3code-claude-title-", "--t3-scratch-"]"#)
                .unwrap();
        assert_eq!(retired.session_filters, vec!["-t3code-claude-title-"]);
        let custom = Settings::from_toml(r#"session_filters = ["--t3-scratch-", "mine"]"#).unwrap();
        assert_eq!(custom.session_filters, vec!["--t3-scratch-", "mine"]);
    }

    #[test]
    fn default_round_trips() {
        let text = Settings::default().to_toml();
        assert_eq!(Settings::from_toml(&text).unwrap(), Settings::default());
    }

    #[test]
    fn full_example_parses() {
        assert_eq!(Settings::from_toml(SAMPLE_TOML).unwrap(), sample());
    }

    #[test]
    fn free_placement_parses() {
        let settings =
            Settings::from_toml("[position.placement]\nmode = \"free\"\nx = -1500\ny = 40")
                .unwrap();
        assert_eq!(
            settings.position.placement,
            Placement::Free { x: -1500, y: 40 }
        );
        assert_eq!(settings.position.monitor, None);
    }

    #[test]
    fn partial_file_takes_defaults() {
        let settings = Settings::from_toml(
            r#"[position]
monitor = "\\\\.\\DISPLAY1""#,
        )
        .unwrap();
        assert_eq!(
            settings.position.monitor,
            Some("\\\\.\\DISPLAY1".to_string())
        );
        assert_eq!(
            settings.position.placement,
            Placement::Snapped {
                anchor: Anchor::TopCenter
            }
        );
        assert!(settings.prices.is_empty());
        assert_eq!(
            settings.session_filters,
            Settings::default().session_filters
        );
    }

    #[test]
    fn explicit_empty_session_filters_stays_empty() {
        let settings = Settings::from_toml("session_filters = []").unwrap();
        assert_eq!(settings.session_filters, Vec::<String>::new());
    }

    #[test]
    fn partial_price_missing_fields_are_zero() {
        let settings = Settings::from_toml("[prices.\"m\"]\ninput = 1.0").unwrap();
        assert_eq!(settings.prices["m"], price(1.0, 0.0, 0.0, 0.0, 0.0));
    }

    #[test]
    fn price_with_wrong_type_is_error() {
        assert!(Settings::from_toml("[prices.\"m\"]\ninput = \"abc\"").is_err());
    }

    #[test]
    fn a_long_context_tier_without_a_threshold_is_error() {
        let text = "[prices.\"m\"]\ninput = 1.0\n\n[prices.\"m\".long_context]\ninput = 3.0\n";
        let error = Settings::from_toml(text).expect_err("a tier needs its threshold");
        assert!(error.to_string().contains("above_prompt_tokens"), "{error}");
    }

    #[test]
    fn unknown_placement_mode_is_error() {
        assert!(Settings::from_toml("[position.placement]\nmode = \"orbit\"").is_err());
    }

    #[test]
    fn free_placement_without_y_is_error() {
        assert!(Settings::from_toml("[position.placement]\nmode = \"free\"\nx = 1").is_err());
    }

    #[test]
    fn unknown_top_level_and_table_keys_are_ignored() {
        let settings = Settings::from_toml("unknown = 1\n[extra]\nk = 2").unwrap();
        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn unknown_keys_inside_position_and_price_are_ignored() {
        let text = "[position]\nbogus = 1\n[position.placement]\nmode = \"snapped\"\nanchor = \"bottom-right\"\njunk = true\n[prices.\"m\"]\ninput = 1.0\nextra = \"x\"";
        let settings = Settings::from_toml(text).unwrap();
        assert_eq!(
            settings.position.placement,
            Placement::Snapped {
                anchor: Anchor::BottomRight
            }
        );
        assert_eq!(settings.prices["m"], price(1.0, 0.0, 0.0, 0.0, 0.0));
    }

    #[test]
    fn malformed_toml_is_error() {
        assert!(Settings::from_toml("not toml = = =").is_err());
    }

    #[test]
    fn error_is_displayable_std_error() {
        let error = Settings::from_toml("not toml = = =").unwrap_err();
        let as_std: &dyn std::error::Error = &error;
        assert!(!as_std.to_string().is_empty());
        assert!(error.to_string().contains("invalid"));
    }

    #[test]
    fn rich_settings_round_trip() {
        let settings = Settings {
            position: Position {
                monitor: Some("\\\\.\\DISPLAY3".to_string()),
                placement: Placement::Free { x: 300, y: -20 },
            },
            prices: BTreeMap::from([
                ("a".to_string(), price(1.0, 2.0, 3.0, 4.0, 5.0)),
                ("b".to_string(), price(0.25, 0.5, 0.0, 0.0, 0.0)),
                ("c".to_string(), price(0.0, 0.0, 0.0, 0.125, 0.25)),
            ]),
            session_filters: vec!["custom-one".to_string(), "custom-two".to_string()],
            share_rings: ShareRings::Tokens,
            share_period: SharePeriod::Month,
            limit_ring: LimitRingMode::Both,
            outer_ring: OuterRing::FiveHour,
            time_mark: TimeMark::Off,
            show_speed: true,
            island_speed_mode: IslandSpeedMode::Combined,
            island_speed_window: SpeedWindow::S30,
            row_speed_window: SpeedWindow::M2,
        };
        let text = settings.to_toml();
        assert_eq!(Settings::from_toml(&text).unwrap(), settings);
    }

    #[test]
    fn every_anchor_parses_from_kebab_name_and_round_trips() {
        let cases = [
            ("top-left", Anchor::TopLeft),
            ("top-center", Anchor::TopCenter),
            ("top-right", Anchor::TopRight),
            ("bottom-left", Anchor::BottomLeft),
            ("bottom-center", Anchor::BottomCenter),
            ("bottom-right", Anchor::BottomRight),
        ];
        for (name, anchor) in cases {
            let text = format!("[position.placement]\nmode = \"snapped\"\nanchor = \"{name}\"");
            let settings = Settings::from_toml(&text).unwrap();
            assert_eq!(
                settings.position.placement,
                Placement::Snapped { anchor },
                "anchor {name}"
            );
            let written = settings.to_toml();
            assert_eq!(
                Settings::from_toml(&written).unwrap(),
                settings,
                "round trip of anchor {name}"
            );
            assert!(
                written.contains(&format!("anchor = \"{name}\"")),
                "{written}"
            );
        }
    }

    #[test]
    fn serialized_layout_puts_arrays_before_tables() {
        let text = sample().to_toml();
        let first_table = text
            .find('[')
            .expect("serialized settings must have a table");
        let filters = text
            .find("session_filters = [")
            .expect("serialized settings must carry session_filters");
        assert!(filters < first_table, "{text}");
        assert_eq!(text.find("session_filters"), Some(0), "{text}");
        assert!(text.contains("[position.placement]"), "{text}");
        assert!(text.contains("[prices.\"qwen3.8-flash-next\"]"), "{text}");
        assert!(text.contains("mode = \"snapped\""), "{text}");
        assert!(text.contains("anchor = \"top-center\""), "{text}");
        assert!(text.contains("input = 0.5"), "{text}");
        assert!(text.contains("output = 2.0"), "{text}");
        assert!(text.contains("cache_read = 0.05"), "{text}");
        assert!(text.contains("cache_write_5m = 0.0"), "{text}");
        assert!(text.contains("cache_write_1h = 0.0"), "{text}");
        assert!(text.contains("DISPLAY2"), "{text}");
        assert_eq!(Settings::from_toml(&text).unwrap(), sample());
    }

    fn moved() -> Position {
        Position {
            monitor: Some("\\\\.\\DISPLAY1".to_string()),
            placement: Placement::Free { x: 40, y: 20 },
        }
    }

    #[test]
    fn with_position_on_empty_text_keeps_only_the_position() {
        let text = with_position("", &moved()).expect("empty text is valid");
        assert_eq!(
            Settings::from_toml(&text).unwrap(),
            Settings {
                position: moved(),
                ..Settings::default()
            }
        );
    }

    #[test]
    fn with_position_keeps_a_hand_added_price() {
        let text = with_position(
            "[prices.\"my-model\"]\ninput = 1.0\noutput = 2.0\ncache_read = 0.1\ncache_write_5m = 0.0\ncache_write_1h = 0.0\n",
            &moved(),
        )
        .expect("a valid file has a rewrite");
        let settings = Settings::from_toml(&text).unwrap();
        assert_eq!(settings.position, moved());
        assert_eq!(settings.prices["my-model"], price(1.0, 2.0, 0.1, 0.0, 0.0));
    }

    #[test]
    fn with_position_keeps_keys_this_version_does_not_know() {
        let text =
            with_position("start_hidden = true\n", &moved()).expect("unknown keys load fine");
        assert!(text.contains("start_hidden = true"), "{text}");
    }

    #[test]
    fn with_position_keeps_the_session_filters() {
        let text = with_position("session_filters = [\"-x-\"]\n", &moved())
            .expect("a valid file has a rewrite");
        assert_eq!(
            Settings::from_toml(&text).unwrap().session_filters,
            vec!["-x-"]
        );
    }

    #[test]
    fn with_position_refuses_a_half_typed_file() {
        assert_eq!(with_position("[prices.other\n", &moved()), None);
    }

    #[test]
    fn with_position_refuses_a_position_of_the_wrong_type() {
        assert_eq!(with_position("position = 5", &moved()), None);
    }

    fn one_change() -> BTreeMap<String, Option<ModelPrice>> {
        BTreeMap::from([("my-model".to_string(), Some(price(1.0, 2.0, 0.1, 0.0, 0.0)))])
    }

    fn flat(value: f64) -> ModelPrice {
        price(value, value, value, value, value)
    }

    #[test]
    fn with_price_changes_on_empty_text_writes_the_price() {
        let text = with_price_changes("", &one_change()).expect("empty text is valid");
        let settings = Settings::from_toml(&text).unwrap();
        assert_eq!(settings.prices["my-model"], price(1.0, 2.0, 0.1, 0.0, 0.0));
    }

    #[test]
    fn with_price_changes_keeps_the_position_and_keys_this_version_does_not_know() {
        let text = with_price_changes(
            "[position]\nmonitor = \"\\\\\\\\.\\\\DISPLAY2\"\nstart_hidden = true\n",
            &one_change(),
        )
        .expect("a valid file has a rewrite");
        let settings = Settings::from_toml(&text).unwrap();
        assert_eq!(
            settings.position,
            Position {
                monitor: Some("\\\\.\\DISPLAY2".to_string()),
                placement: Placement::Snapped {
                    anchor: Anchor::TopCenter
                },
            }
        );
        assert!(text.contains("start_hidden = true"), "{text}");
        assert_eq!(settings.prices["my-model"], price(1.0, 2.0, 0.1, 0.0, 0.0));
    }

    #[test]
    fn with_price_changes_keeps_models_and_values_it_was_not_asked_about() {
        let text = with_price_changes(
            "[prices.\"hand-model\"]\ninput = 0.01875\noutput = 2.0\ncache_read = 0.1\ncache_write_5m = 0.0\ncache_write_1h = 0.0\n[prices.\"<synthetic>\"]\ninput = 1.0\n",
            &one_change(),
        )
        .expect("a valid file has a rewrite");
        let settings = Settings::from_toml(&text).unwrap();
        assert_eq!(
            settings.prices["hand-model"],
            price(0.01875, 2.0, 0.1, 0.0, 0.0)
        );
        assert_eq!(
            settings.prices["<synthetic>"],
            price(1.0, 0.0, 0.0, 0.0, 0.0)
        );
        assert_eq!(settings.prices["my-model"], price(1.0, 2.0, 0.1, 0.0, 0.0));
        assert!(text.contains("input = 0.01875"), "{text}");
    }

    #[test]
    fn with_price_changes_keeps_an_unknown_field_inside_a_changed_model() {
        let text = with_price_changes(
            "[prices.\"my-model\"]\ninput = 9.0\nbatch_discount = 0.5\n",
            &one_change(),
        )
        .expect("a valid file has a rewrite");
        assert!(text.contains("batch_discount = 0.5"), "{text}");
        let settings = Settings::from_toml(&text).unwrap();
        assert_eq!(settings.prices["my-model"], price(1.0, 2.0, 0.1, 0.0, 0.0));
    }

    #[test]
    fn with_price_changes_removes_only_the_named_model() {
        let changes = BTreeMap::from([("gone".to_string(), None)]);
        let text = with_price_changes(
            "[prices.\"gone\"]\ninput = 1.0\n[prices.\"kept\"]\ninput = 2.0\n",
            &changes,
        )
        .expect("a valid file has a rewrite");
        let settings = Settings::from_toml(&text).unwrap();
        assert_eq!(settings.prices.keys().collect::<Vec<_>>(), vec!["kept"]);
    }

    #[test]
    fn with_price_changes_removes_the_prices_key_with_the_last_model() {
        let changes = BTreeMap::from([("a".to_string(), None)]);
        let text = with_price_changes(
            "session_filters = [\"-x-\"]\n[prices.\"a\"]\ninput = 1.0\n",
            &changes,
        )
        .expect("a valid file has a rewrite");
        assert!(!text.contains("prices"), "{text}");
        assert!(text.contains("session_filters"), "{text}");
    }

    #[test]
    fn with_price_changes_refuses_a_prices_key_of_the_wrong_type() {
        assert_eq!(with_price_changes("prices = 5\n", &BTreeMap::new()), None);
        assert_eq!(
            with_price_changes("[prices.m]\ninput = \"x\"\n", &BTreeMap::new()),
            None
        );
    }

    #[test]
    fn with_price_changes_refuses_a_half_typed_file() {
        assert_eq!(with_price_changes("[prices.x\n", &one_change()), None);
    }

    #[test]
    fn with_price_changes_round_trips_awkward_model_ids() {
        let ids = [
            "claude-3.5-sonnet",
            "a.b.c",
            "quote\"inside",
            "back\\slash",
            "модель-7",
            "emoji-🦀",
            "",
            "line\nbreak",
            "[x]",
            "prices",
            "tab\there",
            "<synthetic>",
        ];
        let changes: BTreeMap<String, Option<ModelPrice>> = ids
            .iter()
            .enumerate()
            .map(|(index, id)| (id.to_string(), Some(flat(index as f64 + 0.5))))
            .collect();
        let text = with_price_changes("session_filters = []\n", &changes).expect("a valid file");
        let back = Settings::from_toml(&text).expect("the rewrite parses");
        let written: BTreeMap<String, ModelPrice> = changes
            .iter()
            .map(|(model, change)| (model.clone(), change.clone().expect("a price")))
            .collect();
        assert_eq!(back.prices, written, "{text}");
        assert_eq!(back.session_filters, Vec::<String>::new());
    }

    #[test]
    fn share_rings_defaults_to_money_over_a_week() {
        assert_eq!(Settings::default().share_rings, ShareRings::Money);
        assert_eq!(Settings::default().share_period, SharePeriod::Week);
        assert_eq!(
            Settings::from_toml("").unwrap().share_rings,
            ShareRings::Money
        );
        assert_eq!(
            Settings::from_toml("session_filters = []\n")
                .unwrap()
                .share_period,
            SharePeriod::Week
        );
    }

    #[test]
    fn share_rings_round_trips_as_a_lowercase_word() {
        for (name, rings) in [
            ("off", ShareRings::Off),
            ("money", ShareRings::Money),
            ("tokens", ShareRings::Tokens),
        ] {
            let settings = Settings {
                share_rings: rings,
                ..Settings::default()
            };
            let text = settings.to_toml();
            assert!(
                text.contains(&format!("share_rings = \"{name}\"")),
                "{text}"
            );
            assert_eq!(Settings::from_toml(&text).unwrap().share_rings, rings);
        }
    }

    #[test]
    fn share_period_round_trips_as_a_lowercase_word() {
        for (name, period) in [
            ("today", SharePeriod::Today),
            ("week", SharePeriod::Week),
            ("month", SharePeriod::Month),
        ] {
            let settings = Settings {
                share_period: period,
                ..Settings::default()
            };
            let text = settings.to_toml();
            assert!(
                text.contains(&format!("share_period = \"{name}\"")),
                "{text}"
            );
            assert_eq!(Settings::from_toml(&text).unwrap().share_period, period);
        }
    }

    #[test]
    fn the_ring_and_period_choices_take_their_segment_indices() {
        assert_eq!(ShareRings::Off.index(), 0);
        assert_eq!(ShareRings::Money.index(), 1);
        assert_eq!(ShareRings::Tokens.index(), 2);
        for (index, rings) in [
            (0u8, ShareRings::Off),
            (1, ShareRings::Money),
            (2, ShareRings::Tokens),
        ] {
            assert_eq!(ShareRings::from_index(index), rings, "index {index}");
        }
        for index in [3, 9, u8::MAX] {
            assert_eq!(
                ShareRings::from_index(index),
                ShareRings::Money,
                "index {index}"
            );
        }
        assert_eq!(SharePeriod::Today.index(), 0);
        assert_eq!(SharePeriod::Week.index(), 1);
        assert_eq!(SharePeriod::Month.index(), 2);
        for (index, period) in [
            (0u8, SharePeriod::Today),
            (1, SharePeriod::Week),
            (2, SharePeriod::Month),
        ] {
            assert_eq!(SharePeriod::from_index(index), period, "index {index}");
        }
        for index in [3, 9, u8::MAX] {
            assert_eq!(
                SharePeriod::from_index(index),
                SharePeriod::Week,
                "index {index}"
            );
        }
    }

    #[test]
    fn the_limit_ring_controls_take_their_segment_indices() {
        assert_eq!(LimitRingMode::Both.index(), 0);
        assert_eq!(LimitRingMode::FiveHour.index(), 1);
        assert_eq!(LimitRingMode::Week.index(), 2);
        assert_eq!(LimitRingMode::Fuller.index(), 3);
        assert_eq!(LimitRingMode::Off.index(), 4);
        for (index, mode) in [
            (0u8, LimitRingMode::Both),
            (1, LimitRingMode::FiveHour),
            (2, LimitRingMode::Week),
            (3, LimitRingMode::Fuller),
            (4, LimitRingMode::Off),
        ] {
            assert_eq!(LimitRingMode::from_index(index), mode, "index {index}");
        }
        for index in [5, 9, u8::MAX] {
            assert_eq!(
                LimitRingMode::from_index(index),
                LimitRingMode::Both,
                "index {index}"
            );
        }
        assert_eq!(OuterRing::FiveHour.index(), 0);
        assert_eq!(OuterRing::Week.index(), 1);
        assert_eq!(OuterRing::from_index(0), OuterRing::FiveHour);
        assert_eq!(OuterRing::from_index(1), OuterRing::Week);
        for index in [2, 9, u8::MAX] {
            assert_eq!(
                OuterRing::from_index(index),
                OuterRing::FiveHour,
                "index {index}"
            );
        }
    }

    fn choice_shape<C: Choice>(name: &str) {
        assert_eq!(C::ALL.len(), C::LABELS.len(), "{name}");
        let words = C::ALL
            .iter()
            .map(|choice| choice.word())
            .collect::<Vec<&str>>();
        let unique = words
            .iter()
            .copied()
            .collect::<std::collections::BTreeSet<&str>>()
            .len();
        assert_eq!(unique, words.len(), "{name} words repeat: {words:?}");
    }

    #[test]
    fn every_choice_offers_a_label_per_option_and_words_do_not_repeat() {
        choice_shape::<ShareRings>("share_rings");
        choice_shape::<SharePeriod>("share_period");
        choice_shape::<LimitRingMode>("limit_ring");
        choice_shape::<OuterRing>("outer_ring");
        choice_shape::<TimeMark>("time_mark");
        choice_shape::<IslandSpeedMode>("island_speed_mode");
        choice_shape::<SpeedWindow>("speed_window");
        assert_eq!(
            labels::<ShareRings>(),
            ["Off", "$", "Tokens"].map(str::to_string)
        );
        assert_eq!(
            labels::<SharePeriod>(),
            ["Today", "Week", "30 days"].map(str::to_string)
        );
        assert_eq!(
            labels::<LimitRingMode>(),
            ["Both", "5 h", "Week", "Fuller", "Off"].map(str::to_string)
        );
        assert_eq!(labels::<OuterRing>(), ["5 h", "Week"].map(str::to_string));
        assert_eq!(labels::<TimeMark>(), ["Off", "On"].map(str::to_string));
        assert_eq!(
            labels::<IslandSpeedMode>(),
            ["Throughput", "Combined"].map(str::to_string)
        );
        assert_eq!(
            labels::<SpeedWindow>(),
            ["5 s", "15 s", "30 s", "60 s", "2 m", "5 m"].map(str::to_string)
        );
    }

    #[test]
    fn every_stored_default_is_the_default_of_its_choice() {
        assert_eq!(SHARE_RINGS.default, ShareRings::default());
        assert_eq!(SHARE_PERIOD.default, SharePeriod::default());
        assert_eq!(LIMIT_RING.default, LimitRingMode::default());
        assert_eq!(OUTER_RING.default, OuterRing::default());
        assert_eq!(TIME_MARK.default, TimeMark::default());
        assert_eq!(ISLAND_SPEED_MODE.default, IslandSpeedMode::default());
        assert_eq!(ISLAND_SPEED_WINDOW.default, ISLAND_SPEED_DEFAULT);
        assert_eq!(ROW_SPEED_WINDOW.default, ROW_SPEED_DEFAULT);
    }

    #[test]
    fn every_limit_ring_mode_round_trips_as_a_lowercase_word() {
        for (word, mode) in [
            ("both", LimitRingMode::Both),
            ("five_hour", LimitRingMode::FiveHour),
            ("week", LimitRingMode::Week),
            ("fuller", LimitRingMode::Fuller),
            ("off", LimitRingMode::Off),
        ] {
            let settings = Settings {
                limit_ring: mode,
                ..Settings::default()
            };
            let text = settings.to_toml();
            assert!(text.contains(&format!("limit_ring = \"{word}\"")), "{text}");
            assert_eq!(Settings::from_toml(&text).unwrap().limit_ring, mode);
        }
    }

    #[test]
    fn every_outer_ring_choice_round_trips_as_a_lowercase_word() {
        for (word, outer) in [
            ("five_hour", OuterRing::FiveHour),
            ("week", OuterRing::Week),
        ] {
            let settings = Settings {
                outer_ring: outer,
                ..Settings::default()
            };
            let text = settings.to_toml();
            assert!(text.contains(&format!("outer_ring = \"{word}\"")), "{text}");
            assert_eq!(Settings::from_toml(&text).unwrap().outer_ring, outer);
        }
    }

    #[test]
    fn the_time_mark_defaults_to_on_and_round_trips_as_a_lowercase_word() {
        assert_eq!(Settings::default().time_mark, TimeMark::On);
        for (word, mark) in [("off", TimeMark::Off), ("on", TimeMark::On)] {
            let settings = Settings {
                time_mark: mark,
                ..Settings::default()
            };
            let text = settings.to_toml();
            assert!(text.contains(&format!("time_mark = \"{word}\"")), "{text}");
            assert_eq!(Settings::from_toml(&text).unwrap().time_mark, mark);
        }
    }

    #[test]
    fn an_off_time_mark_survives_the_file_and_an_unknown_word_reads_on() {
        let saved = Settings::from_toml("session_filters = []\ntime_mark = \"off\"\n").unwrap();
        assert_eq!(saved.time_mark, TimeMark::Off);
        let broken = Settings::from_toml("session_filters = []\ntime_mark = \"banana\"\n").unwrap();
        assert_eq!(broken.time_mark, TimeMark::On);
    }

    #[test]
    fn a_file_without_the_ring_keys_reads_both_and_five_hour() {
        let old = "session_filters = [\"-x-\"]\n[position]\nmonitor = \"\\\\\\\\.\\\\DISPLAY2\"\n[prices.\"m\"]\ninput = 1.0\n";
        let settings = Settings::from_toml(old).expect("a file written before the ring keys loads");
        assert_eq!(settings.limit_ring, LimitRingMode::Both);
        assert_eq!(settings.outer_ring, OuterRing::FiveHour);
        let empty = Settings::from_toml("").unwrap();
        assert_eq!(empty.limit_ring, LimitRingMode::Both);
        assert_eq!(empty.outer_ring, OuterRing::FiveHour);
    }

    #[test]
    fn an_unknown_ring_word_or_type_reads_the_default_without_breaking_the_file() {
        let text = "limit_ring = \"spiral\"\nouter_ring = 7\n";
        let settings =
            Settings::from_toml(text).expect("an unknown ring value must not break the file");
        assert_eq!(settings.limit_ring, LimitRingMode::Both);
        assert_eq!(settings.outer_ring, OuterRing::FiveHour);
    }

    #[test]
    fn the_speed_windows_default_to_60s_for_the_island_and_5m_for_the_rows() {
        assert_eq!(Settings::default().island_speed_window, SpeedWindow::M1);
        assert_eq!(Settings::default().row_speed_window, SpeedWindow::M5);
        assert_eq!(
            Settings::from_toml("").unwrap().island_speed_window,
            SpeedWindow::M1
        );
        assert_eq!(
            Settings::from_toml("").unwrap().row_speed_window,
            SpeedWindow::M5
        );
    }

    #[test]
    fn every_speed_window_round_trips_as_its_word() {
        for (word, window) in [
            ("5s", SpeedWindow::S5),
            ("15s", SpeedWindow::S15),
            ("30s", SpeedWindow::S30),
            ("60s", SpeedWindow::M1),
            ("2m", SpeedWindow::M2),
            ("5m", SpeedWindow::M5),
        ] {
            let settings = Settings {
                island_speed_window: window,
                row_speed_window: window,
                ..Settings::default()
            };
            let text = settings.to_toml();
            assert!(
                text.contains(&format!("island_speed_window = \"{word}\"")),
                "{text}"
            );
            assert!(
                text.contains(&format!("row_speed_window = \"{word}\"")),
                "{text}"
            );
            assert_eq!(Settings::from_toml(&text).unwrap(), settings, "{word}");
        }
    }

    #[test]
    fn the_five_second_window_round_trips_as_5s() {
        let settings = Settings {
            island_speed_window: SpeedWindow::S5,
            row_speed_window: SpeedWindow::S5,
            ..Settings::default()
        };
        let text = settings.to_toml();
        assert!(text.contains("island_speed_window = \"5s\""), "{text}");
        assert!(text.contains("row_speed_window = \"5s\""), "{text}");
        assert_eq!(Settings::from_toml(&text).unwrap(), settings);
    }

    #[test]
    fn the_speed_window_controls_take_their_segment_indices() {
        for (index, word, window) in [
            (0u8, "5s", SpeedWindow::S5),
            (1, "15s", SpeedWindow::S15),
            (2, "30s", SpeedWindow::S30),
            (3, "60s", SpeedWindow::M1),
            (4, "2m", SpeedWindow::M2),
            (5, "5m", SpeedWindow::M5),
        ] {
            assert_eq!(window.index(), index, "{word}");
            assert_eq!(
                SpeedWindow::from_index_or(index, ISLAND_SPEED_DEFAULT),
                window,
                "{word}"
            );
            assert_eq!(SpeedWindow::of_word(word), Some(window), "{word}");
            let text = format!("island_speed_window = \"{word}\"\n");
            let settings = Settings::from_toml(&text)
                .unwrap_or_else(|error| panic!("{text} must load: {error}"));
            assert_eq!(settings.island_speed_window, window, "{word}");
        }
    }

    #[test]
    fn an_unknown_speed_window_index_falls_back_to_the_default_of_its_own_window() {
        for index in [6, 9, u8::MAX] {
            assert_eq!(
                SpeedWindow::from_index_or(index, ISLAND_SPEED_DEFAULT),
                SpeedWindow::M1,
                "island index {index}"
            );
            assert_eq!(
                SpeedWindow::from_index_or(index, ROW_SPEED_DEFAULT),
                SpeedWindow::M5,
                "row index {index}"
            );
        }
    }

    #[test]
    fn with_choice_refuses_a_valid_toml_that_is_not_settings() {
        assert_eq!(
            with_choice("position = 5\n", &LIMIT_RING, LimitRingMode::Week),
            None
        );
    }

    #[test]
    fn a_capitalised_choice_word_reads_the_default_of_its_key() {
        let settings = Settings::from_toml(
            "share_rings = \"TOKENS\"\nshare_period = \"MONTH\"\nlimit_ring = \"Week\"\nouter_ring = \"Week\"\nisland_speed_mode = \"Combined\"\nisland_speed_window = \"5M\"\nrow_speed_window = \"2M\"\n",
        )
        .expect("a capitalised word must not break the file");
        assert_eq!(settings.share_rings, ShareRings::Money);
        assert_eq!(settings.share_period, SharePeriod::Week);
        assert_eq!(settings.limit_ring, LimitRingMode::Both);
        assert_eq!(settings.outer_ring, OuterRing::FiveHour);
        assert_eq!(settings.island_speed_mode, IslandSpeedMode::Throughput);
        assert_eq!(settings.island_speed_window, SpeedWindow::M1);
        assert_eq!(settings.row_speed_window, SpeedWindow::M5);
    }

    #[test]
    fn an_unknown_speed_window_word_or_type_reads_the_default_without_breaking_the_file() {
        let settings = Settings::from_toml(
            "island_speed_window = \"week\"\nrow_speed_window = 5\nshow_speed = true\n",
        )
        .expect("an unknown speed window value must not break the file");
        assert_eq!(settings.island_speed_window, SpeedWindow::M1);
        assert_eq!(settings.row_speed_window, SpeedWindow::M5);
        assert!(settings.show_speed);
    }

    #[test]
    fn saving_a_speed_window_keeps_the_prices_the_position_and_the_other_window() {
        let saved = with_choice(&sample().to_toml(), &ISLAND_SPEED_WINDOW, SpeedWindow::S15)
            .expect("an island window must be savable over the sample file");
        let settings = Settings::from_toml(&saved).unwrap();
        assert_eq!(settings.island_speed_window, SpeedWindow::S15);
        assert_eq!(settings.row_speed_window, SpeedWindow::M5);
        assert_eq!(settings.prices, sample().prices);
        assert_eq!(settings.position, sample().position);
        let saved = with_choice(&saved, &ROW_SPEED_WINDOW, SpeedWindow::M2)
            .expect("a row window must be savable");
        let settings = Settings::from_toml(&saved).unwrap();
        assert_eq!(settings.island_speed_window, SpeedWindow::S15);
        assert_eq!(settings.row_speed_window, SpeedWindow::M2);
        assert_eq!(settings.prices, sample().prices);
        assert_eq!(settings.position, sample().position);
        assert_eq!(saved.matches("island_speed_window").count(), 1, "{saved}");
        assert_eq!(saved.matches("row_speed_window").count(), 1, "{saved}");
    }

    #[test]
    fn an_old_file_with_only_the_pill_speed_window_key_reads_it() {
        let settings = Settings::from_toml("session_filters = []\npill_speed_window = \"15s\"\n")
            .expect("a file written before the rename must load");
        assert_eq!(settings.island_speed_window, SpeedWindow::S15);
    }

    #[test]
    fn the_island_speed_window_key_wins_over_the_old_pill_key() {
        let settings = Settings::from_toml(
            "session_filters = []\npill_speed_window = \"15s\"\nisland_speed_window = \"2m\"\n",
        )
        .expect("a file carrying both keys must load");
        assert_eq!(settings.island_speed_window, SpeedWindow::M2);
    }

    #[test]
    fn a_broken_island_speed_window_falls_back_to_the_valid_old_pill_key() {
        for broken in ["\"7s\"", "5"] {
            let text = format!("pill_speed_window = \"15s\"\nisland_speed_window = {broken}\n");
            let settings = Settings::from_toml(&text)
                .unwrap_or_else(|error| panic!("{text} must load: {error}"));
            assert_eq!(
                settings.island_speed_window,
                SpeedWindow::S15,
                "a broken island_speed_window = {broken} must not bury the valid old key"
            );
        }
    }

    #[test]
    fn saving_the_island_speed_window_writes_the_new_key_and_drops_the_old_one() {
        let old = sample().to_toml().replace(
            "island_speed_window = \"60s\"",
            "pill_speed_window = \"30s\"",
        );
        assert!(old.contains("pill_speed_window"), "{old}");
        let saved = with_choice(&old, &ISLAND_SPEED_WINDOW, SpeedWindow::S15)
            .expect("a valid file has a rewrite");
        assert!(saved.contains("island_speed_window = \"15s\""), "{saved}");
        assert!(!saved.contains("pill_speed_window"), "{saved}");
        assert_eq!(saved.matches("island_speed_window").count(), 1, "{saved}");
        let settings = Settings::from_toml(&saved).unwrap();
        assert_eq!(
            settings,
            Settings {
                island_speed_window: SpeedWindow::S15,
                ..sample()
            }
        );
    }

    #[test]
    fn the_island_speed_mode_defaults_to_throughput() {
        assert_eq!(
            Settings::default().island_speed_mode,
            IslandSpeedMode::Throughput
        );
        assert_eq!(
            Settings::from_toml("").unwrap().island_speed_mode,
            IslandSpeedMode::Throughput
        );
    }

    #[test]
    fn the_island_speed_mode_round_trips_as_a_word() {
        for (word, mode) in [
            ("throughput", IslandSpeedMode::Throughput),
            ("combined", IslandSpeedMode::Combined),
        ] {
            let text = format!("session_filters = []\nisland_speed_mode = \"{word}\"\n");
            let settings = Settings::from_toml(&text)
                .expect("a saved speed mode word must load without failing the file");
            assert_eq!(settings.island_speed_mode, mode, "{word}");
            let written = Settings {
                island_speed_mode: mode,
                ..Settings::default()
            }
            .to_toml();
            assert!(
                written.contains(&format!("island_speed_mode = \"{word}\"")),
                "{written}"
            );
            assert_eq!(
                Settings::from_toml(&written).unwrap().island_speed_mode,
                mode
            );
        }
    }

    #[test]
    fn an_unknown_speed_mode_word_or_type_reads_the_default_without_breaking_the_file() {
        for value in ["\"velocity\"", "2", "true"] {
            let text = format!("island_speed_mode = {value}\nrow_speed_window = \"30s\"\n");
            let settings = Settings::from_toml(&text)
                .expect("an unknown speed mode value must not break the file");
            assert_eq!(
                settings.island_speed_mode,
                IslandSpeedMode::Throughput,
                "{value}"
            );
            assert_eq!(settings.row_speed_window, SpeedWindow::S30, "{value}");
        }
    }

    #[test]
    fn saving_the_island_speed_mode_writes_one_key_and_keeps_the_other_choices() {
        let saved = with_choice(
            &sample().to_toml(),
            &ISLAND_SPEED_MODE,
            IslandSpeedMode::Combined,
        )
        .expect("a speed mode must be savable over the sample file");
        assert!(
            saved.contains("island_speed_mode = \"combined\""),
            "{saved}"
        );
        assert_eq!(saved.matches("island_speed_mode").count(), 1, "{saved}");
        let settings = Settings::from_toml(&saved).unwrap();
        assert_eq!(settings.island_speed_mode, IslandSpeedMode::Combined);
        assert_eq!(settings.island_speed_window, SpeedWindow::M1);
        assert_eq!(settings.row_speed_window, SpeedWindow::M5);
        assert_eq!(settings.prices, sample().prices);
        assert_eq!(settings.position, sample().position);
    }

    #[test]
    fn the_limit_ring_defaults_are_both_and_five_hour() {
        assert_eq!(Settings::default().limit_ring, LimitRingMode::Both);
        assert_eq!(Settings::default().outer_ring, OuterRing::FiveHour);
    }

    #[test]
    fn the_speed_is_off_until_the_file_asks_for_it() {
        assert!(!Settings::default().show_speed);
        assert!(!Settings::from_toml("").unwrap().show_speed);
        assert!(
            Settings::from_toml("show_speed = true\n")
                .unwrap()
                .show_speed
        );
        assert!(
            !Settings::from_toml("show_speed = false\n")
                .unwrap()
                .show_speed
        );
    }

    #[test]
    fn a_speed_setting_of_the_wrong_type_reads_off_without_breaking_the_file() {
        let settings = Settings::from_toml("show_speed = \"on\"\nshare_rings = \"tokens\"\n")
            .expect("a speed value of the wrong type must not break the file");
        assert!(!settings.show_speed);
        assert_eq!(settings.share_rings, ShareRings::Tokens);
        let numeric = Settings::from_toml("show_speed = 1\n").unwrap();
        assert!(!numeric.show_speed);
    }

    #[test]
    fn the_speed_choice_survives_every_other_save() {
        let base = "show_speed = true\nshare_rings = \"tokens\"\n[prices.\"m\"]\ninput = 1.0\n";
        let moved = with_position(base, &Position::default()).expect("position saves");
        assert!(moved.contains("show_speed = true"), "{moved}");
        let rings =
            with_share_rings(base, ShareRings::Money, SharePeriod::Month).expect("rings save");
        assert!(rings.contains("show_speed = true"), "{rings}");
        let ring =
            with_choice(base, &LIMIT_RING, LimitRingMode::Week).expect("the limit ring saves");
        assert!(ring.contains("show_speed = true"), "{ring}");
        let outer = with_choice(base, &OUTER_RING, OuterRing::Week).expect("the outer ring saves");
        assert!(outer.contains("show_speed = true"), "{outer}");
        for text in [moved, rings, ring, outer] {
            let back = Settings::from_toml(&text).expect("the file stays readable");
            assert!(back.show_speed, "{text}");
            assert_eq!(back.prices["m"], price(1.0, 0.0, 0.0, 0.0, 0.0));
        }
    }

    #[test]
    fn with_show_speed_writes_only_its_own_key() {
        let base = "[prices.\"m\"]\ninput = 1.0\n";
        let on = with_show_speed(base, true).expect("the speed choice saves");
        assert!(on.contains("show_speed = true"), "{on}");
        assert!(on.contains("[prices.m]"), "{on}");
        assert!(Settings::from_toml(&on).unwrap().show_speed);
        let off = with_show_speed(&on, false).expect("the speed choice saves again");
        assert!(off.contains("show_speed = false"), "{off}");
        assert_eq!(off.matches("show_speed").count(), 1, "{off}");
        assert!(!Settings::from_toml(&off).unwrap().show_speed);
    }

    #[test]
    fn with_show_speed_refuses_a_half_typed_file() {
        assert!(with_show_speed("session_filters = []\n[prices.other\n", true).is_none());
    }

    #[test]
    fn a_file_written_before_the_share_period_key_still_reads_its_period() {
        let old = "session_filters = [\"-x-\"]\nshare_rings = \"month\"\n[position]\nmonitor = \"\\\\\\\\.\\\\DISPLAY2\"\n[prices.\"m\"]\ninput = 1.0\n";
        let settings =
            Settings::from_toml(old).expect("a file with a period word in share_rings must load");
        assert_eq!(settings.share_rings, ShareRings::Money);
        assert_eq!(settings.share_period, SharePeriod::Month);
        assert_eq!(settings.session_filters, vec!["-x-"]);
        assert_eq!(
            settings.position.monitor,
            Some("\\\\.\\DISPLAY2".to_string())
        );
        assert_eq!(settings.prices["m"], price(1.0, 0.0, 0.0, 0.0, 0.0));
        for (word, period) in [
            ("today", SharePeriod::Today),
            ("week", SharePeriod::Week),
            ("month", SharePeriod::Month),
        ] {
            let text = format!("share_rings = \"{word}\"\n");
            let migrated = Settings::from_toml(&text).unwrap();
            assert_eq!(migrated.share_rings, ShareRings::Money, "{text}");
            assert_eq!(migrated.share_period, period, "{text}");
        }
    }

    #[test]
    fn the_share_period_key_wins_over_a_period_word_in_share_rings() {
        let migrated =
            Settings::from_toml("share_rings = \"today\"\nshare_period = \"month\"\n").unwrap();
        assert_eq!(migrated.share_rings, ShareRings::Money);
        assert_eq!(migrated.share_period, SharePeriod::Month);
    }

    #[test]
    fn off_keeps_its_saved_period_and_an_absent_one_defaults_to_the_week() {
        let off = Settings::from_toml("share_rings = \"off\"\n").unwrap();
        assert_eq!(off.share_rings, ShareRings::Off);
        assert_eq!(off.share_period, SharePeriod::Week);
        let kept =
            Settings::from_toml("share_rings = \"off\"\nshare_period = \"today\"\n").unwrap();
        assert_eq!(kept.share_period, SharePeriod::Today);
    }

    #[test]
    fn an_unknown_share_rings_value_falls_back_to_the_default() {
        for value in ["\"fortnight\"", "5", "true", "{ a = 1 }"] {
            let text = format!("share_rings = {value}\nsession_filters = [\"-x-\"]\n");
            let settings = Settings::from_toml(&text)
                .unwrap_or_else(|error| panic!("{text} must load: {error}"));
            assert_eq!(settings.share_rings, ShareRings::Money, "{text}");
            assert_eq!(settings.share_period, SharePeriod::Week, "{text}");
            assert_eq!(settings.session_filters, vec!["-x-"], "{text}");
        }
    }

    #[test]
    fn an_unknown_share_period_falls_back_to_the_week() {
        for value in ["\"fortnight\"", "5", "true", "[1]"] {
            let text = format!("share_rings = \"tokens\"\nshare_period = {value}\n");
            let settings = Settings::from_toml(&text)
                .unwrap_or_else(|error| panic!("{text} must load: {error}"));
            assert_eq!(settings.share_rings, ShareRings::Tokens, "{text}");
            assert_eq!(settings.share_period, SharePeriod::Week, "{text}");
        }
    }

    #[test]
    fn with_share_rings_writes_both_keys_and_keeps_prices_and_position() {
        let created = with_share_rings(&sample().to_toml(), ShareRings::Money, SharePeriod::Week)
            .expect("a valid file");
        let text = with_share_rings(&created, ShareRings::Tokens, SharePeriod::Month)
            .expect("a valid file has a rewrite");
        assert!(text.contains("share_rings = \"tokens\""), "{text}");
        assert!(text.contains("share_period = \"month\""), "{text}");
        let settings = Settings::from_toml(&text).unwrap();
        assert_eq!(
            settings,
            Settings {
                share_rings: ShareRings::Tokens,
                share_period: SharePeriod::Month,
                ..sample()
            }
        );
        let created_tables = &created[created.find("\n[").expect("a table") + 1..];
        let text_tables = &text[text.find("\n[").expect("a table") + 1..];
        assert_eq!(created_tables, text_tables, "{text}");
        assert_eq!(
            with_share_rings("[prices.x\n", ShareRings::Off, SharePeriod::Week),
            None
        );
    }

    #[test]
    fn with_share_rings_replaces_a_period_word_saved_under_the_old_key() {
        let old = "share_rings = \"week\"\nsession_filters = [\"-x-\"]\n";
        let settings = Settings::from_toml(old).unwrap();
        assert_eq!(settings.share_rings, ShareRings::Money);
        assert_eq!(settings.share_period, SharePeriod::Week);
        let text = with_share_rings(old, settings.share_rings, settings.share_period)
            .expect("a valid file has a rewrite");
        assert!(text.contains("share_rings = \"money\""), "{text}");
        assert!(text.contains("share_period = \"week\""), "{text}");
        assert!(!text.contains("share_rings = \"week\""), "{text}");
    }

    #[test]
    fn with_share_rings_keeps_keys_this_version_does_not_know() {
        let text = with_share_rings(
            "start_hidden = true\n[prices.\"m\"]\ninput = 1.0\n",
            ShareRings::Off,
            SharePeriod::Today,
        )
        .expect("a valid file has a rewrite");
        assert!(text.contains("start_hidden = true"), "{text}");
        assert!(text.contains("share_rings = \"off\""), "{text}");
        assert!(text.contains("share_period = \"today\""), "{text}");
        let settings = Settings::from_toml(&text).unwrap();
        assert_eq!(settings.share_rings, ShareRings::Off);
        assert_eq!(settings.share_period, SharePeriod::Today);
        assert_eq!(settings.prices["m"], price(1.0, 0.0, 0.0, 0.0, 0.0));
    }

    #[test]
    fn a_user_price_with_a_long_context_tier_round_trips_through_the_file() {
        let text = "[prices.\"m\"]\ninput = 1.0\noutput = 2.0\ncache_read = 0.1\ncache_write_5m = 1.25\ncache_write_1h = 2.0\n\n[prices.\"m\".long_context]\nabove_prompt_tokens = 200000\ninput = 3.0\noutput = 9.0\ncache_read = 0.3\ncache_write_5m = 3.75\ncache_write_1h = 6.0\n";
        let settings = Settings::from_toml(text)
            .unwrap_or_else(|error| panic!("a tiered price must load: {error}"));
        assert_eq!(settings.prices["m"], tiered_price());
        let written = settings.to_toml();
        assert_eq!(
            Settings::from_toml(&written).unwrap(),
            settings,
            "{written}"
        );
        assert!(
            !sample().to_toml().contains("long_context"),
            "a price without a tier must not write a tier table: {}",
            sample().to_toml()
        );
    }

    #[test]
    fn with_price_changes_writes_the_tier_table_and_removes_it_with_the_price_s_none() {
        let saved = with_price_changes(
            "[prices.\"m\"]\ninput = 1.0\n",
            &BTreeMap::from([("m".to_string(), Some(tiered_price()))]),
        )
        .expect("a valid file has a rewrite");
        assert!(saved.contains("[prices.m.long_context]"), "{saved}");
        assert!(saved.contains("above_prompt_tokens = 200000"), "{saved}");
        let back = Settings::from_toml(&saved).expect("the tiered file reads back");
        assert_eq!(back.prices["m"], tiered_price());
        let removed = with_price_changes(
            &saved,
            &BTreeMap::from([("m".to_string(), Some(price(1.0, 2.0, 0.1, 1.25, 2.0)))]),
        )
        .expect("a valid file has a rewrite");
        assert!(!removed.contains("long_context"), "{removed}");
        let back = Settings::from_toml(&removed).expect("the untiered file reads back");
        assert_eq!(back.prices["m"], price(1.0, 2.0, 0.1, 1.25, 2.0));
    }
}
