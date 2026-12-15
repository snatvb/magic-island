#[macro_use]
extern crate magic_island_log;

mod atomic;
mod carry_over;
pub mod cli;
mod paths;
#[cfg(test)]
mod price_tests;
mod save;
#[cfg(test)]
mod test_support;

pub use atomic::write_atomically;
pub use carry_over::carry_over_old_data;
pub use paths::*;
pub use save::*;

use std::path::Path;

use magic_island_ledger::Ledger;
use magic_island_pricing::PriceTable;
use magic_island_settings::Settings;

use crate::cli::Options;

#[derive(Debug)]
pub struct LoadedSettings {
    pub settings: Settings,
    pub warning: Option<String>,
}

pub fn load_settings(path: Option<&Path>) -> LoadedSettings {
    let Some(path) = path else {
        return LoadedSettings {
            settings: Settings::default(),
            warning: None,
        };
    };
    match std::fs::read_to_string(path) {
        Ok(text) => match Settings::from_toml(&text) {
            Ok(settings) => LoadedSettings {
                settings,
                warning: None,
            },
            Err(error) => fallback(path, &error),
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => LoadedSettings {
            settings: Settings::default(),
            warning: None,
        },
        Err(error) => fallback(path, &error),
    }
}

pub fn settings_from_options(options: &Options) -> LoadedSettings {
    load_settings(settings_file(options).as_deref())
}

pub fn load_ledger(path: &Path, prices: &PriceTable, filters: &[String]) -> Ledger {
    stored_ledger(path)
        .filter(|ledger| ledger.fits(&prices.tiers(), filters))
        .unwrap_or_else(|| Ledger::new(prices.tiers(), filters.to_vec()))
}

pub fn load_provisional_ledger(
    path: &Path,
    prices: &PriceTable,
    filters: &[String],
) -> Option<Ledger> {
    stored_ledger(path)
        .filter(|ledger| !ledger.is_empty() && !ledger.fits(&prices.tiers(), filters))
}

fn stored_ledger(path: &Path) -> Option<Ledger> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| Ledger::from_json(&text).ok())
}

pub fn instance_name(settings_file: Option<&Path>) -> String {
    let text = match settings_file {
        Some(path) => std::path::absolute(path)
            .unwrap_or_else(|_| path.to_path_buf())
            .to_string_lossy()
            .to_lowercase(),
        None => "default".to_string(),
    };
    format!("Local\\magic-island-{:016x}", fnv1a(text.as_bytes()))
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325;
    for byte in bytes {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn fallback(path: &Path, error: &dyn std::error::Error) -> LoadedSettings {
    LoadedSettings {
        settings: Settings::default(),
        warning: Some(format!(
            "settings {}: {error}; using defaults",
            path.display()
        )),
    }
}

#[cfg(test)]
mod tests;
