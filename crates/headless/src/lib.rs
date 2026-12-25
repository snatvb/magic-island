#[macro_use]
extern crate magic_island_log;

use std::path::Path;
use std::sync::{Arc, mpsc};
use std::time::Instant;

use magic_island_engine::Outputs;
use magic_island_engine::sources::source_from_options;
use magic_island_platform::instance::{InstanceGuard, claim_instance};
use magic_island_store::cli::Options;
use magic_island_sync::{Hub, HubTimings, Network, Tailnet};

mod limits;
mod peers;
mod server;
#[cfg(test)]
mod tests;
mod updates;

use peers::{CurrentHub, EngineEvents, HubOutput, hub_settings};
use server::Server;
use updates::ToldUpdates;
pub use updates::{OwnUpdates, Updater};

const REFUSED: i32 = 2;
const FAILED: i32 = 1;
const ALREADY_RUNNING: &str = "Magic Island already runs with this settings file; stop it or pass another file with --settings";

struct Running {
    server: Server,
    _instance: Option<InstanceGuard>,
}

#[derive(Debug)]
struct StartError {
    exit_code: i32,
    reason: String,
}

impl StartError {
    fn refused(what_to_do: &str, settings_file: Option<&Path>) -> StartError {
        let file = settings_file.map(|file| format!(" ({})", file.display()));
        StartError {
            exit_code: REFUSED,
            reason: format!("{what_to_do}{}", file.unwrap_or_default()),
        }
    }

    fn failed(reason: impl ToString) -> StartError {
        StartError {
            exit_code: FAILED,
            reason: reason.to_string(),
        }
    }
}

// Without inline here and below, this crate compiles the generic engine once more: +120 KB in the exe of the app.
#[inline]
pub fn run(options: &Options) -> i32 {
    run_with_updates(options, None)
}

#[inline]
pub fn run_with_updates(options: &Options, updates: Option<OwnUpdates>) -> i32 {
    run_on(options, updates, Arc::new(Tailnet), HubTimings::default())
}

#[inline]
fn run_on(
    options: &Options,
    updates: Option<OwnUpdates>,
    network: Arc<dyn Network>,
    timings: HubTimings,
) -> i32 {
    match start(options, updates, network, timings) {
        Ok(mut running) => {
            running.server.stay(options.exit_after);
            running.server.hub.stop();
            0
        }
        Err(StartError { exit_code, reason }) => {
            log_line!("cannot start: {reason}");
            exit_code
        }
    }
}

#[inline]
fn start(
    options: &Options,
    updates: Option<OwnUpdates>,
    network: Arc<dyn Network>,
    timings: HubTimings,
) -> Result<Running, StartError> {
    let settings_file = magic_island_store::settings_file(options);
    let refused = |what_to_do| StartError::refused(what_to_do, settings_file.as_deref());
    let name = magic_island_store::instance_name(settings_file.as_deref());
    let instance = match claim_instance(&name) {
        Ok(None) => return Err(refused(ALREADY_RUNNING)),
        Ok(claimed) => claimed,
        Err(error) => {
            log_line!("single instance check failed: {error}");
            None
        }
    };
    magic_island_store::carry_over_old_data(options);
    let loaded = magic_island_store::settings_from_options(options);
    if let Some(unreadable) = loaded.warning {
        return Err(StartError {
            exit_code: REFUSED,
            reason: unreadable.replace(magic_island_store::USING_DEFAULTS, ""),
        });
    }
    let settings = loaded.settings;
    let hub_settings = hub_settings(&settings.sync, updates.is_some()).map_err(refused)?;
    let hub = CurrentHub::new(Hub::new(hub_settings));
    let source = source_from_options(options, &settings)
        .map_err(StartError::failed)?
        .with_peer_output(Box::new(HubOutput(Arc::clone(&hub))));
    let switches = source.speed_switches();
    let outputs = Outputs {
        on_maintenance: |_: &mut _| {},
        on_snapshot: |_| {},
        on_usage: |_| {},
        on_compare: |_| {},
    };
    let data_events =
        magic_island_engine::spawn_data_thread(source, outputs).map_err(StartError::failed)?;
    let gate =
        limits::start(options, &settings, switches, &data_events).map_err(StartError::failed)?;
    let (asked, wishes) = mpsc::channel();
    let events = Arc::new(EngineEvents {
        data_events,
        gate,
        wishes: asked,
    });
    let server = Server {
        hub,
        events,
        wishes,
        sync: settings.sync,
        updates: updates.map(|own| ToldUpdates::at_start(own, Instant::now())),
        settings_file,
        network,
        timings,
    };
    server.start_links();
    Ok(Running {
        server,
        _instance: instance,
    })
}
