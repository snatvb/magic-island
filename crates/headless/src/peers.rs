use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use magic_island_engine::PeerOutput;
use magic_island_island::usage::UsageParts;
use magic_island_island::{IslandSnapshot, MachineLimits};
use magic_island_protocol::{DataEvent, MachineWish, ViewSettings};
use magic_island_settings::{MachineIcon, SharedNews, SyncSettings};
use magic_island_sync::{Hub, HubSettings, PeerEvents, UsagePeriod, own_version};

use crate::limits::LimitsGate;

const SWITCHED_OFF: &str = "sharing with other machines is off; set enabled = true in [sync]";
const NO_NAME: &str =
    "this machine has no usable name; set name in [sync], up to 64 characters without /";
const NO_MACHINES: &str =
    "no other machine is listed; add its Tailscale name to accept or connect in [sync]";

pub(crate) fn hub_settings(
    sync: &SyncSettings,
    takes_update: bool,
) -> Result<HubSettings, &'static str> {
    if !sync.enabled {
        return Err(SWITCHED_OFF);
    }
    let name = sync.usable_name().ok_or(NO_NAME)?;
    if sync.is_empty() {
        return Err(NO_MACHINES);
    }
    Ok(HubSettings {
        name: name.to_string(),
        icon: sync.icon.unwrap_or(MachineIcon::Server),
        port: sync.port(),
        connect: sync.connect.clone(),
        accept: sync.accept.clone(),
        version: own_version(),
        takes_update,
    })
}

pub(crate) struct CurrentHub(Mutex<Hub>);

impl CurrentHub {
    pub fn new(hub: Hub) -> Arc<CurrentHub> {
        Arc::new(CurrentHub(Mutex::new(hub)))
    }

    pub fn get(&self) -> Hub {
        self.lock().clone()
    }

    pub fn replace(&self, hub: Hub) {
        *self.lock() = hub;
    }

    pub fn stop(&self) {
        self.get().stop();
    }

    fn lock(&self) -> MutexGuard<'_, Hub> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub(crate) struct HubOutput(pub(crate) Arc<CurrentHub>);

impl PeerOutput for HubOutput {
    fn own_view(&mut self, _view: ViewSettings) {}

    fn limits(&mut self, peer: &str, limits: &[MachineLimits]) {
        self.0.get().limits(peer, limits);
    }

    fn state(&mut self, peer: &str, snapshot: &IslandSnapshot) {
        self.0.get().state(peer, snapshot);
    }

    fn usage(&mut self, peer: &str, usage: &UsageParts) {
        self.0.get().usage(peer, usage);
    }
}

pub(crate) struct AskedWish {
    pub peer: String,
    pub wish: MachineWish,
}

pub(crate) struct EngineEvents {
    pub data_events: Sender<DataEvent>,
    pub gate: Arc<LimitsGate>,
    pub wishes: Sender<AskedWish>,
}

impl EngineEvents {
    pub fn new_hub_starts(&self) {
        self.gate.everybody_left();
        let _ = self.data_events.send(DataEvent::PeersWanted(true));
    }

    fn tell_view(&self, peer: &str, view: Option<ViewSettings>) {
        let _ = self.data_events.send(DataEvent::PeerView {
            peer: peer.to_string(),
            view: view.map(Box::new),
        });
    }
}

impl PeerEvents for EngineEvents {
    fn joined(&self, _peer: &str, _icon: MachineIcon, _former_name: Option<&str>) {}

    fn view(&self, peer: &str, view: ViewSettings) {
        self.gate.viewed(peer, Instant::now());
        self.tell_view(peer, Some(view));
    }

    fn shared(&self, _peer: &str, _news: SharedNews) {}

    fn wanted(&self, peer: &str, wish: MachineWish) {
        let _ = self.wishes.send(AskedWish {
            peer: peer.to_string(),
            wish,
        });
    }

    fn usage_wanted(&self, peer: &str, period: UsagePeriod) {
        let _ = self.data_events.send(DataEvent::PeerUsageRequested {
            peer: peer.to_string(),
            period,
        });
    }

    fn limits(&self, _peer: &str, _limits: Vec<MachineLimits>) {}

    fn state(&self, _peer: &str, _snapshot: IslandSnapshot) {}

    fn usage(&self, _peer: &str, _usage: UsageParts) {}

    fn left(&self, peer: &str) {
        self.gate.left(peer);
        self.tell_view(peer, None);
    }
}
