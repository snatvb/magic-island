use super::{Choice, Settings};
use magic_island_shared::color::Rgb;
use toml::{Table, Value};

const fn rgb(hex: u32) -> Rgb {
    Rgb {
        red: (hex >> 16) as u8,
        green: (hex >> 8) as u8,
        blue: hex as u8,
    }
}

const WHITE: Rgb = rgb(0xFFFFFF);
const SILVER: Rgb = rgb(0x98989F);
const SLATE: Rgb = rgb(0x636366);
const MINT: Rgb = rgb(0x30D158);
const YELLOW: Rgb = rgb(0xFFD60A);
const ORANGE: Rgb = rgb(0xFF9F0A);
const RED: Rgb = rgb(0xFF453A);

pub const DEFAULT_OVERRUN_COLOR: Rgb = RED;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RingStyle {
    #[default]
    Default,
    Calm,
    Custom,
}

impl Choice for RingStyle {
    const ALL: &'static [Self] = &[RingStyle::Default, RingStyle::Calm, RingStyle::Custom];
    const LABELS: &'static [&'static str] = &["Default", "Calm", "Custom"];

    fn word(self) -> &'static str {
        match self {
            RingStyle::Default => "default",
            RingStyle::Calm => "calm",
            RingStyle::Custom => "custom",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LimitColors {
    pub on_pace: Rgb,
    pub little_left: Rgb,
    pub over_pace: Rgb,
    pub almost_out: Rgb,
}

pub const DEFAULT_LIMIT_COLORS: LimitColors = LimitColors {
    on_pace: MINT,
    little_left: YELLOW,
    over_pace: ORANGE,
    almost_out: RED,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LimitPalette {
    pub outer_calm: Rgb,
    pub inner_calm: Rgb,
    pub on_pace: Rgb,
    pub little_left: Rgb,
    pub over_pace: Rgb,
    pub almost_out: Rgb,
    pub track: Rgb,
    pub mark: Rgb,
    pub overrun: Rgb,
}

const DEFAULT_PALETTE: LimitPalette = LimitPalette {
    outer_calm: WHITE,
    inner_calm: SILVER,
    on_pace: MINT,
    little_left: YELLOW,
    over_pace: ORANGE,
    almost_out: RED,
    track: rgb(0x2C2C2E),
    mark: rgb(0xF2F2F7),
    overrun: DEFAULT_OVERRUN_COLOR,
};

const CALM_PALETTE: LimitPalette = LimitPalette {
    outer_calm: SILVER,
    inner_calm: SLATE,
    on_pace: SILVER,
    little_left: SILVER,
    over_pace: SILVER,
    almost_out: RED,
    track: rgb(0x1C1C1E),
    mark: WHITE,
    overrun: DEFAULT_OVERRUN_COLOR,
};

pub fn limit_palette(style: RingStyle, custom: Option<&LimitColors>) -> LimitPalette {
    match style {
        RingStyle::Default => DEFAULT_PALETTE,
        RingStyle::Calm => CALM_PALETTE,
        RingStyle::Custom => custom.map_or(DEFAULT_PALETTE, custom_palette),
    }
}

fn custom_palette(colors: &LimitColors) -> LimitPalette {
    LimitPalette {
        on_pace: colors.on_pace,
        little_left: colors.little_left,
        over_pace: colors.over_pace,
        almost_out: colors.almost_out,
        ..DEFAULT_PALETTE
    }
}

impl LimitColors {
    pub(super) fn read(value: Option<&Value>) -> Option<Self> {
        let table = value?.as_table()?;
        Some(Self {
            on_pace: read_slot(table, "on_pace", DEFAULT_LIMIT_COLORS.on_pace),
            little_left: read_slot(table, "little_left", DEFAULT_LIMIT_COLORS.little_left),
            over_pace: read_slot(table, "over_pace", DEFAULT_LIMIT_COLORS.over_pace),
            almost_out: read_slot(table, "almost_out", DEFAULT_LIMIT_COLORS.almost_out),
        })
    }
}

fn read_slot(table: &Table, key: &str, default: Rgb) -> Rgb {
    table
        .get(key)
        .and_then(|value| value.clone().try_into().ok())
        .unwrap_or(default)
}

pub fn with_rings(text: &str, settings: &Settings) -> Option<String> {
    Settings::from_toml(text).ok()?;
    let mut table: Table = toml::from_str(text).ok()?;
    table.insert(
        "ring_style".to_string(),
        Value::String(settings.ring_style.unwrap_or_default().word().to_string()),
    );
    table.remove("ring_colors");
    if let Some(colors) = &settings.limit_colors {
        table.insert("limit_colors".to_string(), Value::try_from(colors).ok()?);
    }
    match settings.overrun_color {
        Some(color) => {
            table.insert("overrun_color".to_string(), Value::try_from(color).ok()?);
        }
        None => {
            table.remove("overrun_color");
        }
    }
    toml::to_string(&table).ok()
}
