use std::collections::BTreeSet;
use std::io;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use magic_island_engine::sources::limit_sources;
use magic_island_limit_fetch::{
    FetchState, FetchTimings, LimitsSchedule, LimitsSource, LimitsThread, REFRESH_EVERY,
    read_first_fake_limits, spawn_limits_thread,
};
use magic_island_protocol::{DataEvent, SpeedWindowSwitches};
use magic_island_settings::Settings;
use magic_island_store::cli::Options;

#[cfg(test)]
mod tests;

#[derive(Default)]
struct Demand {
    viewers: BTreeSet<String>,
    round_fetches: bool,
    last_fetch: Option<Instant>,
}

impl Demand {
    fn viewed(&mut self, peer: &str, now: Instant) -> bool {
        let first = self.viewers.is_empty();
        self.viewers.insert(peer.to_lowercase());
        let recently = |started| now.saturating_duration_since(started) < REFRESH_EVERY;
        first && !self.last_fetch.is_some_and(recently)
    }

    fn left(&mut self, peer: &str) {
        self.viewers.remove(&peer.to_lowercase());
    }

    fn everybody_left(&mut self) {
        self.viewers.clear();
    }

    fn round_starts(&mut self, now: Instant) {
        self.round_fetches = !self.viewers.is_empty();
        if self.round_fetches {
            self.last_fetch = Some(now);
        }
    }
}

pub(crate) struct LimitsGate {
    demand: Mutex<Demand>,
    wake: Sender<()>,
}

impl LimitsGate {
    pub fn new() -> (Arc<LimitsGate>, Receiver<()>) {
        let (wake, woken) = mpsc::channel();
        let demand = Mutex::default();
        (Arc::new(LimitsGate { demand, wake }), woken)
    }

    pub fn viewed(&self, peer: &str, now: Instant) {
        if self.demand().viewed(peer, now) {
            let _ = self.wake.send(());
        }
    }

    pub fn left(&self, peer: &str) {
        self.demand().left(peer);
    }

    pub fn everybody_left(&self) {
        self.demand().everybody_left();
    }

    fn demand(&self) -> MutexGuard<'_, Demand> {
        self.demand.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub(crate) fn start(
    options: &Options,
    settings: &Settings,
    switches: SpeedWindowSwitches,
    data_events: &Sender<DataEvent>,
) -> io::Result<Arc<LimitsGate>> {
    let (gate, woken) = LimitsGate::new();
    if options.no_limits {
        return Ok(gate);
    }
    let sources = limit_sources(options, settings);
    let Some(path) = &options.fake_limits else {
        fetch_on_demand(sources, &gate, woken, switches, data_events.clone())?;
        return Ok(gate);
    };
    match read_first_fake_limits(path, &sources) {
        Ok((provider, windows)) => {
            let _ = data_events.send(DataEvent::Limits {
                provider,
                windows,
                problem: None,
            });
        }
        Err(error) => log_line!("limits: {error}"),
    }
    Ok(gate)
}

fn fetch_on_demand(
    sources: Vec<LimitsSource>,
    gate: &Arc<LimitsGate>,
    wake: Receiver<()>,
    switches: SpeedWindowSwitches,
    sink: Sender<DataEvent>,
) -> io::Result<()> {
    let (starting, running) = (Arc::clone(gate), Arc::clone(gate));
    spawn_limits_thread(LimitsThread {
        sources,
        schedule: LimitsSchedule {
            every: REFRESH_EVERY,
            timings: FetchTimings::default(),
        },
        sink,
        wake,
        shown: Box::new(move |provider| {
            running.demand().round_fetches && switches.limits_shown(provider)
        }),
        fetching: Box::new(move |state| {
            if state != FetchState::Idle {
                starting.demand().round_starts(Instant::now());
            }
        }),
    })
    .map(drop)
}
