#[macro_use]
extern crate magic_island_log;

mod atomic;
mod carry_over;
pub mod cli;
mod cursor_key;
mod paths;
#[cfg(test)]
mod price_tests;
mod save;
mod shared_book;
#[cfg(test)]
mod test_support;

pub use atomic::write_atomically;
pub use carry_over::carry_over_old_data;
pub use cursor_key::*;
pub use paths::*;
pub use save::*;
pub use shared_book::*;

use std::collections::BTreeMap;
use std::path::Path;

use magic_island_ledger::Ledger;
use magic_island_pricing::PriceTable;
use magic_island_settings::Settings;

use crate::cli::Options;

pub const USING_DEFAULTS: &str = "; using defaults";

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

#[derive(Debug)]
pub struct LoadedLedgers {
    pub ledger: Ledger,
    pub provisional: Option<Ledger>,
}

impl LoadedLedgers {
    fn fresh(tiers: BTreeMap<String, u64>, filters: &[String]) -> LoadedLedgers {
        LoadedLedgers {
            ledger: Ledger::new(tiers, filters.to_vec()),
            provisional: None,
        }
    }
}

pub fn load_ledgers(path: &Path, prices: &PriceTable, filters: &[String]) -> LoadedLedgers {
    let tiers = prices.tiers();
    match stored_ledger(path) {
        None => LoadedLedgers::fresh(tiers, filters),
        Some(stored) if stored.fits(&tiers, filters) => LoadedLedgers {
            ledger: stored,
            provisional: None,
        },
        Some(stored) if stored.is_empty() => LoadedLedgers::fresh(tiers, filters),
        Some(stored) => LoadedLedgers {
            ledger: Ledger::new(tiers, filters.to_vec()),
            provisional: Some(stored),
        },
    }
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
            "settings {}: {error}{USING_DEFAULTS}",
            path.display()
        )),
    }
}

#[cfg(test)]
mod tests;
