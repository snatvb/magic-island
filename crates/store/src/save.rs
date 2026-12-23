use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use magic_island_pricing::PriceOverride;
use magic_island_settings::{
    AgentSwitches, AnyChoice, HiddenLimits, LimitAlerts, Position, Settings, SyncSettings,
    shared_changes, with_agent_switches, with_choice_index, with_compare_against,
    with_drag_hint_seen, with_font, with_island_size, with_limit_alerts, with_model_groups,
    with_panel_limits, with_position, with_price_changes, with_rings, with_shared_changes,
    with_show_speed, with_sync, with_whole,
};
use magic_island_shared::screen::IslandSize;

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

pub fn save_choices(path: &Path, changes: &[(&dyn AnyChoice, u8)]) -> std::io::Result<()> {
    let not_saved = changes.first().map_or("", |(choice, _)| choice.not_saved());
    save_field(
        path,
        not_saved,
        |text| {
            changes
                .iter()
                .try_fold(text.to_string(), |text, (choice, index)| {
                    with_choice_index(&text, *choice, *index)
                })
        },
        || {
            let mut settings = Settings::default();
            for (choice, index) in changes {
                choice.set_index(&mut settings, *index);
            }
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

pub fn save_rings(path: &Path, settings: &Settings) -> std::io::Result<()> {
    save_field(
        path,
        "the rings were not saved",
        |text| with_rings(text, settings),
        || {
            Settings {
                ring_style: Some(settings.ring_style.unwrap_or_default()),
                limit_colors: settings.limit_colors,
                overrun_color: settings.overrun_color,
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

pub fn save_panel_limits(path: &Path, hidden: &HiddenLimits) -> std::io::Result<()> {
    save_field(
        path,
        "the panel limits were not saved",
        |text| with_panel_limits(text, hidden),
        || {
            Settings {
                panel_limits: hidden.clone(),
                ..Settings::default()
            }
            .to_toml()
        },
    )
}

pub fn save_agent_switches(path: &Path, switches: &AgentSwitches) -> std::io::Result<()> {
    save_field(
        path,
        "the agent switches were not saved",
        |text| with_agent_switches(text, switches),
        || {
            Settings {
                agents: switches.clone(),
                ..Settings::default()
            }
            .to_toml()
        },
    )
}

pub fn save_sync(path: &Path, sync: &SyncSettings) -> std::io::Result<()> {
    save_field(
        path,
        "the machines were not saved",
        |text| with_sync(text, sync),
        || {
            Settings {
                sync: sync.clone(),
                ..Settings::default()
            }
            .to_toml()
        },
    )
}

pub fn save_whole(path: &Path, settings: &Settings) -> std::io::Result<()> {
    save_field(
        path,
        "the settings were not saved",
        |text| with_whole(text, settings),
        || settings.to_toml(),
    )
}

pub fn save_shared(path: &Path, before: &Settings, after: &Settings) -> std::io::Result<()> {
    let changes = shared_changes(before, after);
    save_field(
        path,
        "the settings of the other machine were not saved",
        |text| with_shared_changes(text, &changes),
        || after.to_toml(),
    )
}

pub fn save_limit_alerts(path: &Path, alerts: &LimitAlerts) -> std::io::Result<()> {
    save_field(
        path,
        "the limit alerts were not saved",
        |text| with_limit_alerts(text, alerts),
        || {
            Settings {
                limit_alerts: alerts.clone(),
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
    changes: &BTreeMap<String, Option<PriceOverride>>,
) -> std::io::Result<BTreeMap<String, PriceOverride>> {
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

fn added_prices(
    changes: &BTreeMap<String, Option<PriceOverride>>,
) -> BTreeMap<String, PriceOverride> {
    changes
        .iter()
        .filter_map(|(model, change)| change.clone().map(|price| (model.clone(), price)))
        .collect()
}

pub fn save_model_groups(
    path: &Path,
    groups: &BTreeMap<String, Vec<String>>,
) -> std::io::Result<BTreeMap<String, Vec<String>>> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => with_model_groups(&text, groups).ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "settings file is not valid TOML; the model groups were not saved",
            )
        })?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Settings {
            model_groups: groups.clone(),
            ..Settings::default()
        }
        .to_toml(),
        Err(error) => return Err(error),
    };
    write_atomically(path, &text)?;
    Settings::from_toml(&text)
        .map(|settings| settings.model_groups)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error.to_string()))
}

pub fn save_compare_against(path: &Path, against: &[String]) -> std::io::Result<()> {
    save_field(
        path,
        "the compared models were not saved",
        |text| with_compare_against(text, against),
        || {
            Settings {
                compare_against: Some(against.to_vec()),
                ..Settings::default()
            }
            .to_toml()
        },
    )
}
