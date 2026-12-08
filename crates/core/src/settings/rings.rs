use super::{Choice, Settings};
use crate::color::Rgb;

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
const DEEP_MINT: Rgb = rgb(0x218E3C);
const ORANGE: Rgb = rgb(0xFF9F0A);
const DEEP_ORANGE: Rgb = rgb(0xAD6C07);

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
pub struct RingColors {
    pub outer_on_pace: Rgb,
    pub outer_over_pace: Rgb,
    pub inner_on_pace: Rgb,
    pub inner_over_pace: Rgb,
}

pub const DEFAULT_RING_COLORS: RingColors = RingColors {
    outer_on_pace: MINT,
    outer_over_pace: ORANGE,
    inner_on_pace: DEEP_MINT,
    inner_over_pace: DEEP_ORANGE,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RingPaletteColors {
    pub outer_calm: Rgb,
    pub inner_calm: Rgb,
    pub outer_on_pace: Rgb,
    pub outer_over_pace: Rgb,
    pub inner_on_pace: Rgb,
    pub inner_over_pace: Rgb,
    pub track: Rgb,
    pub mark: Rgb,
}

const DEFAULT_PALETTE: RingPaletteColors = RingPaletteColors {
    outer_calm: WHITE,
    inner_calm: SILVER,
    outer_on_pace: MINT,
    outer_over_pace: ORANGE,
    inner_on_pace: DEEP_MINT,
    inner_over_pace: DEEP_ORANGE,
    track: rgb(0x2C2C2E),
    mark: rgb(0xF2F2F7),
};

const CALM_PALETTE: RingPaletteColors = RingPaletteColors {
    outer_calm: SILVER,
    inner_calm: SLATE,
    outer_on_pace: SILVER,
    outer_over_pace: SILVER,
    inner_on_pace: SLATE,
    inner_over_pace: SLATE,
    track: rgb(0x1C1C1E),
    mark: WHITE,
};

pub fn ring_palette(style: RingStyle, custom: Option<&RingColors>) -> RingPaletteColors {
    match style {
        RingStyle::Default => DEFAULT_PALETTE,
        RingStyle::Calm => CALM_PALETTE,
        RingStyle::Custom => custom.map_or(DEFAULT_PALETTE, custom_palette),
    }
}

fn custom_palette(colors: &RingColors) -> RingPaletteColors {
    RingPaletteColors {
        outer_on_pace: colors.outer_on_pace,
        outer_over_pace: colors.outer_over_pace,
        inner_on_pace: colors.inner_on_pace,
        inner_over_pace: colors.inner_over_pace,
        ..DEFAULT_PALETTE
    }
}

impl RingColors {
    pub(super) fn read(value: Option<&toml::Value>) -> Option<Self> {
        let table = value?.as_table()?;
        Some(Self {
            outer_on_pace: read_slot(table, "outer_on_pace", DEFAULT_RING_COLORS.outer_on_pace),
            outer_over_pace: read_slot(
                table,
                "outer_over_pace",
                DEFAULT_RING_COLORS.outer_over_pace,
            ),
            inner_on_pace: read_slot(table, "inner_on_pace", DEFAULT_RING_COLORS.inner_on_pace),
            inner_over_pace: read_slot(
                table,
                "inner_over_pace",
                DEFAULT_RING_COLORS.inner_over_pace,
            ),
        })
    }
}

fn read_slot(table: &toml::Table, key: &str, default: Rgb) -> Rgb {
    table
        .get(key)
        .and_then(|value| value.clone().try_into().ok())
        .unwrap_or(default)
}

pub fn with_rings(text: &str, style: RingStyle, colors: Option<&RingColors>) -> Option<String> {
    Settings::from_toml(text).ok()?;
    let mut table: toml::Table = toml::from_str(text).ok()?;
    table.insert(
        "ring_style".to_string(),
        toml::Value::String(style.word().to_string()),
    );
    if let Some(colors) = colors {
        table.insert(
            "ring_colors".to_string(),
            toml::Value::try_from(colors).ok()?,
        );
    }
    toml::to_string(&table).ok()
}
