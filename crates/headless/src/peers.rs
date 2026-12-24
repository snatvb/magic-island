use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::Instant;

use magic_island_engine::PeerOutput;
use magic_island_island::usage::UsageParts;
use magic_island_island::{IslandSnapshot, MachineLimits};
use magic_island_protocol::{DataEvent, ViewSettings};
use magic_island_settings::{MachineIcon, SharedNews, SyncSettings};
use magic_island_sync::{Hub, HubSettings, PeerEvents, UsagePeriod};

use crate::limits::LimitsGate;

const SWITCHED_OFF: &str = "sharing with other machines is off; set enabled = true in [sync]";
const NO_NAME: &str =
    "this machine has no usable name; set name in [sync], up to 64 characters without /";
const NO_MACHINES: &str =
    "no other machine is listed; add its Tailscale name to accept or connect in [sync]";

pub(crate) fn hub_settings(sync: &SyncSettings) -> Result<HubSettings, &'static str> {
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
    })
}

pub(crate) struct HubOutput(pub(crate) Hub);

impl PeerOutput for HubOutput {
    fn own_view(&mut self, _view: ViewSettings) {}

    fn limits(&mut self, peer: &str, limits: &[MachineLimits]) {
        self.0.limits(peer, limits);
    }

    fn state(&mut self, peer: &str, snapshot: &IslandSnapshot) {
        self.0.state(peer, snapshot);
    }

    fn usage(&mut self, peer: &str, usage: &UsageParts) {
        self.0.usage(peer, usage);
    }
}

pub(crate) struct EngineEvents {
    pub data_events: Sender<DataEvent>,
    pub gate: Arc<LimitsGate>,
}

impl EngineEvents {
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

    fn icon_wanted(&self, _peer: &str, _icon: MachineIcon) {}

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
