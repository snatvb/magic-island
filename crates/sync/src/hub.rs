use std::collections::BTreeSet;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use magic_island_domain::period::UsagePeriod;
use magic_island_island::usage::UsageParts;
use magic_island_island::{IslandSnapshot, MachineLimits};
use magic_island_protocol::ViewSettings;
use magic_island_settings::MachineIcon;

use crate::registry::Registry;
use crate::station::{Station, spawn};
use crate::{HubStatus, LinkStatus, LinkTimings, MachineState, dial, listen};

const LISTENER_THREAD: &str = "sync-listen";
const DIALLER_THREAD: &str = "sync-dial";
const WAKER_THREAD: &str = "sync-wake";

#[derive(Debug, PartialEq)]
pub struct HubSettings {
    pub name: String,
    pub icon: MachineIcon,
    pub port: u16,
    pub connect: Vec<String>,
    pub accept: Vec<String>,
}

pub trait PeerEvents: Send + Sync + 'static {
    fn joined(&self, peer: &str, icon: MachineIcon);
    fn view(&self, peer: &str, view: ViewSettings);
    fn usage_wanted(&self, peer: &str, period: UsagePeriod);
    fn limits(&self, peer: &str, limits: Vec<MachineLimits>);
    fn state(&self, peer: &str, snapshot: IslandSnapshot);
    fn usage(&self, peer: &str, usage: UsageParts);
    fn left(&self, peer: &str);
}

pub trait Network: Send + Sync + 'static {
    fn listen_on(&self, port: u16) -> Option<SocketAddr>;
    fn addresses_of(&self, host: &str, port: u16) -> Vec<SocketAddr>;
    fn accepted_host(&self, from: IpAddr, accept: &[String]) -> Option<String>;
}

#[derive(Clone, Copy, Debug)]
pub struct HubTimings {
    pub link: LinkTimings,
    pub connect: Duration,
    pub retry: [Duration; 5],
    pub refused: Duration,
    pub steady: Duration,
}

impl Default for HubTimings {
    fn default() -> HubTimings {
        HubTimings {
            link: LinkTimings::default(),
            connect: Duration::from_secs(5),
            retry: [1, 2, 5, 10, 30].map(Duration::from_secs),
            refused: Duration::from_secs(30),
            steady: Duration::from_secs(30),
        }
    }
}

#[derive(Clone)]
pub struct Hub {
    settings: Arc<HubSettings>,
    registry: Arc<Registry>,
}

impl Hub {
    pub fn new(settings: HubSettings) -> Hub {
        Hub {
            registry: Arc::new(Registry::for_machines(&settings)),
            settings: Arc::new(settings),
        }
    }

    pub fn settings(&self) -> &HubSettings {
        &self.settings
    }

    pub fn start_on(
        &self,
        events: Arc<dyn PeerEvents>,
        network: Arc<dyn Network>,
        timings: HubTimings,
    ) {
        if !self.registry.start() {
            return;
        }
        let station = Arc::new(Station {
            settings: Arc::clone(&self.settings),
            registry: Arc::clone(&self.registry),
            events,
            network,
            timings,
        });
        if !self.settings.accept.is_empty() {
            let station = Arc::clone(&station);
            spawn(LISTENER_THREAD, move || listen::keep_listening(&station));
        }
        for host in &self.settings.connect {
            let (station, host) = (Arc::clone(&station), host.clone());
            spawn(DIALLER_THREAD, move || {
                dial::keep_connected(&station, &host)
            });
        }
    }

    pub fn stop(&self) {
        if let Some(address) = self.registry.stop() {
            spawn(WAKER_THREAD, move || listen::wake(address));
        }
        self.registry.wait_for_callbacks();
    }

    pub fn status(&self) -> HubStatus {
        self.registry.status()
    }

    pub fn own_view(&self, view: ViewSettings) {
        self.registry.own_view(view);
    }

    pub fn limits(&self, peer: &str, limits: &[MachineLimits]) {
        if let Some(outbox) = self.registry.outbox(peer) {
            outbox.limits(limits);
        }
    }

    pub fn state(&self, peer: &str, snapshot: &IslandSnapshot) {
        if let Some(outbox) = self.registry.outbox(peer) {
            outbox.state(MachineState::of(snapshot));
        }
    }

    pub fn ask_usage(&self, period: UsagePeriod) {
        for peer in self.linked_peers() {
            if let Some(outbox) = self.registry.outbox(&peer) {
                outbox.ask_usage(period);
            }
        }
    }

    pub fn usage(&self, peer: &str, usage: &UsageParts) {
        if let Some(outbox) = self.registry.outbox(peer) {
            outbox.usage(usage);
        }
    }

    fn linked_peers(&self) -> BTreeSet<String> {
        let machines = self.registry.status().machines.into_iter();
        machines
            .filter_map(|machine| match machine.link {
                LinkStatus::Connected { name, .. } => Some(name),
                _ => None,
            })
            .collect()
    }
}

#[derive(Default)]
pub(crate) struct Trouble {
    reported: Option<String>,
}

impl Trouble {
    pub fn is_news(&mut self, reason: &str) -> bool {
        if self.reported.as_deref() == Some(reason) {
            return false;
        }
        self.reported = Some(reason.to_string());
        true
    }

    pub fn over(&mut self) {
        self.reported = None;
    }
}
