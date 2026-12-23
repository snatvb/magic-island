mod agents;
#[cfg(test)]
mod tests;

pub use agents::limit_sources;

use chrono::{Local, Utc};
use magic_island_domain::period::memory_floor;
use magic_island_ledger::Ledger;
use magic_island_pricing::{PriceSettings, PriceTable};
use magic_island_protocol::{Clock, SpeedWindowSwitches};
use magic_island_settings::Settings;
use magic_island_store::cli::Options;
use magic_island_store::{environment, ledger_file, load_ledgers, t3_db};

use crate::{DataSource, LedgerConfig};

pub fn source_from_options(
    options: &Options,
    settings: &Settings,
) -> Result<DataSource<Local>, String> {
    let specs = agents::agent_specs(options, settings)?;
    let mut prices = PriceTable::embedded();
    prices.set_price_settings(PriceSettings {
        prices: settings.prices.clone(),
        groups: settings.model_groups.clone(),
    });
    let clock = clock_from_options(options);
    let memory_since = memory_floor(
        clock() - chrono::TimeDelta::seconds(magic_island_ledger::LEDGER_GRACE_SECONDS),
        &Local,
    );
    let mut source = specs
        .into_iter()
        .fold(
            DataSource::new(prices.clone(), clock, Local),
            DataSource::with_agent,
        )
        .with_speed_switches(SpeedWindowSwitches::from_settings(settings))
        .with_backfill_thread_priority(set_thread_urgent);
    let (ledger, provisional) = match ledger_file(options) {
        Some(path) => {
            let loaded = load_ledgers(&path, &prices, &settings.session_filters);
            (
                LedgerConfig {
                    path: Some(path),
                    ledger: loaded.ledger,
                    memory_since,
                },
                loaded.provisional,
            )
        }
        None => (
            LedgerConfig {
                path: None,
                ledger: Ledger::new(prices.tiers(), settings.session_filters.clone()),
                memory_since,
            },
            None,
        ),
    };
    source = source.with_ledger(ledger);
    if let Some(provisional) = provisional {
        source = source.with_provisional_ledger(provisional);
    }
    if let Some(db) = t3_db(
        options.t3_db.as_deref(),
        options.logs_dir.as_deref(),
        environment,
    ) {
        source = source.with_t3(db);
    }
    Ok(source)
}

fn set_thread_urgent(urgent: bool) {
    if urgent {
        magic_island_platform::leave_background_mode();
    } else {
        magic_island_platform::run_in_background_mode();
    }
}

pub fn clock_from_options(options: &Options) -> Clock {
    match options.now {
        Some(at) => Box::new(move || at),
        None => Box::new(Utc::now),
    }
}
