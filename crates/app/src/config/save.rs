use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use magic_island_core::pricing::ModelPrice;
use magic_island_core::settings::{
    Choice, IslandSize, Position, RingColors, RingStyle, SHARE_PERIOD, SHARE_RINGS, Settings,
    SharePeriod, ShareRings, Stored, with_choice, with_drag_hint_seen, with_font, with_island_size,
    with_position, with_price_changes, with_rings, with_share_rings, with_show_speed,
};

use super::{LoadedSettings, write_atomically};

pub fn save_target(path: Option<PathBuf>, loaded: &LoadedSettings) -> Option<PathBuf> {
    match loaded.warning {
        Some(_) => None,
        None => path,
    }
}

fn save_field(
    path: &Path,
    not_saved: &str,
    rewrite: impl Fn(&str) -> Option<String>,
    fresh: impl FnOnce() -> String,
) -> std::io::Result<()> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => rewrite(&text).ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("settings file is not valid TOML; {not_saved}"),
            )
        })?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => fresh(),
        Err(error) => return Err(error),
    };
    write_atomically(path, &text)
}

pub fn save_position(path: &Path, position: &Position) -> std::io::Result<()> {
    save_field(
        path,
        "the position was not saved",
        |text| with_position(text, position),
        || {
            Settings {
                position: position.clone(),
                ..Settings::default()
            }
            .to_toml()
        },
    )
}

pub fn save_share_rings(
    path: &Path,
    rings: ShareRings,
    period: SharePeriod,
) -> std::io::Result<()> {
    save_field(
        path,
        SHARE_RINGS.not_saved,
        |text| with_share_rings(text, rings, period),
        || {
            let mut settings = Settings::default();
            *(SHARE_RINGS.field)(&mut settings) = rings;
            *(SHARE_PERIOD.field)(&mut settings) = period;
            settings.to_toml()
        },
    )
}

pub fn save_choice<C: Choice>(path: &Path, stored: &Stored<C>, value: C) -> std::io::Result<()> {
    save_field(
        path,
        stored.not_saved,
        |text| with_choice(text, stored, value),
        || {
            let mut settings = Settings::default();
            *(stored.field)(&mut settings) = value;
            settings.to_toml()
        },
    )
}

pub fn save_island_size(path: &Path, size: IslandSize) -> std::io::Result<()> {
    save_field(
        path,
        "the island size was not saved",
        |text| with_island_size(text, size),
        || {
            Settings {
                island_size: Some(size),
                ..Settings::default()
            }
            .to_toml()
        },
    )
}

pub fn save_font(path: &Path, family: Option<&str>) -> std::io::Result<()> {
    save_field(
        path,
        "the font was not saved",
        |text| with_font(text, family),
        || {
            Settings {
                font: family.map(str::to_string),
                ..Settings::default()
            }
            .to_toml()
        },
    )
}

pub fn save_rings(
    path: &Path,
    style: RingStyle,
    colors: Option<&RingColors>,
) -> std::io::Result<()> {
    save_field(
        path,
        "the rings were not saved",
        |text| with_rings(text, style, colors),
        || {
            Settings {
                ring_style: Some(style),
                ring_colors: colors.copied(),
                ..Settings::default()
            }
            .to_toml()
        },
    )
}

pub fn save_drag_hint_seen(path: &Path) -> std::io::Result<()> {
    save_field(
        path,
        "the drag hint was not saved",
        with_drag_hint_seen,
        || {
            Settings {
                drag_hint_seen: true,
                ..Settings::default()
            }
            .to_toml()
        },
    )
}

pub fn save_show_speed(path: &Path, show_speed: bool) -> std::io::Result<()> {
    save_field(
        path,
        "the speed choice was not saved",
        |text| with_show_speed(text, show_speed),
        || {
            Settings {
                show_speed,
                ..Settings::default()
            }
            .to_toml()
        },
    )
}

pub fn save_prices(
    path: &Path,
    changes: &BTreeMap<String, Option<ModelPrice>>,
) -> std::io::Result<BTreeMap<String, ModelPrice>> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => with_price_changes(&text, changes).ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "settings file is not valid TOML; the prices were not saved",
            )
        })?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Settings {
            prices: added_prices(changes),
            ..Settings::default()
        }
        .to_toml(),
        Err(error) => return Err(error),
    };
    write_atomically(path, &text)?;
    Settings::from_toml(&text)
        .map(|settings| settings.prices)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error.to_string()))
}

fn added_prices(changes: &BTreeMap<String, Option<ModelPrice>>) -> BTreeMap<String, ModelPrice> {
    changes
        .iter()
        .filter_map(|(model, change)| change.clone().map(|price| (model.clone(), price)))
        .collect()
}
