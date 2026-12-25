use std::io;
use std::net::{IpAddr, TcpStream};
use std::sync::Arc;
use std::thread;
use std::time::Instant;

use magic_island_log::log_line;
use magic_island_protocol::MachineWish;
use magic_island_update::Version;

use crate::hub::{HubSettings, HubTimings, Network, PeerEvents, Trouble};
use crate::registry::{Member, Registry, key_of};
use crate::{Hello, Link, LinkEnd, Meeting, Received};

pub(crate) struct Station {
    pub settings: Arc<HubSettings>,
    pub registry: Arc<Registry>,
    pub network: Arc<dyn Network>,
    pub timings: HubTimings,
    pub events: Arc<dyn PeerEvents>,
}

#[derive(Default)]
struct Refusals {
    name: Trouble,
    is_update_reported: bool,
}

impl Station {
    pub fn greet(&self, stream: TcpStream, host: &str, address: IpAddr) -> Result<Link, LinkEnd> {
        let Some(_greeting) = self.registry.greeting(stream.try_clone()?) else {
            return Err(LinkEnd::Stopped);
        };
        let mut meeting = Meeting::greet(stream, self.hello(), self.timings.link)?;
        if meeting.speaks_other_protocol() {
            self.part(&mut meeting, host, address);
        }
        meeting.into_link()
    }

    fn hello(&self) -> Hello {
        let settings = &self.settings;
        Hello {
            app: Some(settings.version),
            takes_update: settings.takes_update,
            update: self.registry.present_update(),
            ..Hello::new(&settings.name, settings.icon)
        }
    }

    fn part(&self, meeting: &mut Meeting, host: &str, address: IpAddr) {
        let registry = &self.registry;
        let wish = registry.met_other_protocol(host, meeting.peer(), address, Instant::now());
        let parting = meeting.part(wish);
        if let Some(version) = wish {
            if parting.is_wish_sent {
                registry.wish_is_sent(address, version, Instant::now());
            } else {
                registry.wish_is_not_sent(address, version);
            }
        }
        let Some(version) = parting.wanted else {
            return;
        };
        let asker = &meeting.peer().name;
        if self.takes_update_to(version) {
            registry.while_running(|| self.events.wanted(asker, MachineWish::Update(version)));
        } else if registry.is_first_refusal_to(address) {
            self.report_refused_update(asker, version);
        }
    }

    pub fn talk(&self, link: Link, member: &Member) {
        let name = member.name();
        if member.name_found_shared() {
            log_line!("sync: two machines are called {name}");
        }
        log_line!("sync: connected to {name}");
        self.registry
            .tell_update_newer_than(link.own_hello().update, member);
        let mut new_icon = Some(link.peer_icon());
        let mut refusals = Refusals::default();
        let end = link.talk(member.outbox(), |received| {
            self.registry.while_current(member, || {
                if let Some(icon) = new_icon.take() {
                    let former_name = self.registry.take_former_name(member);
                    self.events.joined(name, icon, former_name.as_deref());
                }
                match received {
                    Received::View(view) => self.events.view(name, *view),
                    Received::Shared(news) => self.events.shared(name, *news),
                    Received::Wanted(wish) => self.wanted(name, wish, &mut refusals),
                    Received::UpdateState(progress) => self.registry.update_told(member, progress),
                    Received::UsageWanted(period) => self.events.usage_wanted(name, period),
                    Received::Limits(limits) => self.events.limits(name, limits),
                    Received::State(state) => {
                        self.registry.state_arrived(member);
                        self.events.state(name, state.into_snapshot());
                    }
                    Received::Usage(usage) => self.events.usage(name, *usage),
                }
            });
        });
        self.registry.leave(member, || {
            log_line!("sync: disconnected from {name}: {end}");
            self.events.left(name);
        });
    }

    fn wanted(&self, asker: &str, wish: MachineWish, refusals: &mut Refusals) {
        match &wish {
            MachineWish::Name(name) if self.registry.is_linked_to(name) => {
                if refusals.name.is_news(&key_of(name)) {
                    log_line!(
                        "sync: {asker} asks for the name {name}, a linked machine already has it"
                    );
                }
            }
            MachineWish::Update(version) if !self.takes_update_to(*version) => {
                if !std::mem::replace(&mut refusals.is_update_reported, true) {
                    self.report_refused_update(asker, *version);
                }
            }
            _ => self.events.wanted(asker, wish),
        }
    }

    fn takes_update_to(&self, version: Version) -> bool {
        self.settings.takes_update && version > self.settings.version
    }

    fn report_refused_update(&self, asker: &str, version: Version) {
        let reason = if self.settings.takes_update {
            format!("it already has {}", self.settings.version)
        } else {
            "it takes no updates from other machines".to_string()
        };
        log_line!("sync: {asker} asks this machine to update to {version}: ignored, {reason}");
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
