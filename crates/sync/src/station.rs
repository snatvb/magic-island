use std::io;
use std::net::TcpStream;
use std::sync::Arc;
use std::thread;

use magic_island_log::log_line;

use crate::hub::{HubSettings, HubTimings, Network, PeerEvents};
use crate::registry::{Member, Registry};
use crate::{Link, LinkEnd, Received};

pub(crate) struct Station {
    pub settings: Arc<HubSettings>,
    pub registry: Arc<Registry>,
    pub network: Arc<dyn Network>,
    pub timings: HubTimings,
    pub events: Arc<dyn PeerEvents>,
}

impl Station {
    pub fn greet(&self, stream: TcpStream) -> Result<Link, LinkEnd> {
        let Some(_greeting) = self.registry.greeting(stream.try_clone()?) else {
            return Err(LinkEnd::Stopped);
        };
        let HubSettings { name, icon, .. } = &*self.settings;
        Link::greet(stream, name, *icon, self.timings.link)
    }

    pub fn talk(&self, link: Link, member: &Member, former_name: Option<String>) {
        let name = member.name();
        if member.name_found_shared() {
            log_line!("sync: two machines are called {name}");
        }
        log_line!("sync: connected to {name}");
        let mut new_icon = Some(link.peer_icon());
        let end = link.talk(member.outbox(), |received| {
            self.registry.while_current(member, || {
                if let Some(icon) = new_icon.take() {
                    self.events.joined(name, icon, former_name.as_deref());
                }
                match received {
                    Received::View(view) => self.events.view(name, *view),
                    Received::Shared(news) => self.events.shared(name, *news),
                    Received::IconWanted(icon) => self.events.icon_wanted(name, icon),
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
