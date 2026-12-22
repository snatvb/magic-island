use std::io;
use std::net::{IpAddr, SocketAddr, TcpStream};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use magic_island_island::IslandSnapshot;
use magic_island_log::log_line;
use magic_island_protocol::ViewSettings;

use crate::registry::{Member, Registry};
use crate::{Link, LinkEnd, LinkTimings, MachineState, Received, Tailnet, dial, listen};

const LISTENER_THREAD: &str = "sync-listen";
const DIALLER_THREAD: &str = "sync-dial";

#[derive(Debug, PartialEq)]
pub struct HubSettings {
    pub name: String,
    pub port: u16,
    pub connect: Vec<String>,
    pub accept: Vec<String>,
}

pub trait PeerEvents: Send + Sync + 'static {
    fn view(&self, peer: &str, view: ViewSettings);
    fn state(&self, peer: &str, snapshot: IslandSnapshot);
    fn left(&self, peer: &str);
}

pub trait Network: Send + Sync + 'static {
    fn listen_on(&self, port: u16) -> Option<SocketAddr>;
    fn addresses_of(&self, host: &str, port: u16) -> Vec<SocketAddr>;
    fn accepts(&self, from: IpAddr, accept: &[String]) -> bool;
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
            registry: Arc::new(Registry::new(&settings.name)),
            settings: Arc::new(settings),
        }
    }

    pub fn start(&self, events: Arc<dyn PeerEvents>) {
        self.start_on(events, Arc::new(Tailnet), HubTimings::default());
    }

    pub fn start_on(
        &self,
        events: Arc<dyn PeerEvents>,
        network: Arc<dyn Network>,
        timings: HubTimings,
    ) {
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

    pub fn own_view(&self, view: ViewSettings) {
        self.registry.own_view(view);
    }

    pub fn state(&self, peer: &str, snapshot: &IslandSnapshot) {
        if let Some(outbox) = self.registry.outbox(peer) {
            outbox.state(MachineState::of(snapshot));
        }
    }
}

pub(crate) struct Station {
    pub settings: Arc<HubSettings>,
    pub registry: Arc<Registry>,
    pub network: Arc<dyn Network>,
    pub timings: HubTimings,
    events: Arc<dyn PeerEvents>,
}

impl Station {
    pub fn greet(&self, stream: TcpStream) -> Result<Link, LinkEnd> {
        Link::greet(stream, &self.settings.name, self.timings.link)
    }

    pub fn talk(&self, link: Link, member: &Member) {
        let name = member.name();
        if member.name_found_shared() {
            log_line!("sync: two machines are called {name}");
        }
        log_line!("sync: connected to {name}");
        let end = link.talk(member.outbox(), |received| {
            self.registry.while_current(member, || match received {
                Received::View(view) => self.events.view(name, *view),
                Received::State(state) => self.events.state(name, state.into_snapshot()),
            });
        });
        self.registry.leave(member, || {
            log_line!("sync: disconnected from {name}: {end}");
            self.events.left(name);
        });
    }
}

pub(crate) fn spawn(name: &str, work: impl FnOnce() + Send + 'static) {
    let started = thread::Builder::new().name(name.to_string()).spawn(work);
    if let Err(error) = started {
        log_line!("sync: thread {name} is not started: {}", reason(&error));
    }
}

pub(crate) fn reason(error: &io::Error) -> String {
    match error.raw_os_error() {
        Some(code) => format!("{}, code {code}", error.kind()),
        None => error.kind().to_string(),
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
