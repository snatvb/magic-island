use std::net::IpAddr;
use std::time::{Duration, Instant};

use magic_island_protocol::LinkStatus;

use crate::registry::key_of;

#[cfg(test)]
mod tests;

const PROMISE_KEPT_FOR: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(crate) struct Hosts(Vec<Host>);

pub(crate) struct Host {
    pub name: String,
    pub greeted: Option<Greeted>,
    pub met_at: Option<IpAddr>,
    failure: Option<String>,
}

pub(crate) struct Greeted {
    pub peer_key: String,
    pub address: IpAddr,
    untold_former: Option<String>,
    promised: Option<Promise>,
}

struct Promise {
    key: String,
    made: Instant,
}

impl Greeted {
    pub fn is_called(&self, name_key: &str, now: Instant) -> bool {
        self.peer_key == name_key || self.is_promised(name_key, now)
    }

    fn is_promised(&self, name_key: &str, now: Instant) -> bool {
        self.promised.as_ref().is_some_and(|promise| {
            let is_kept = now.saturating_duration_since(promise.made) < PROMISE_KEPT_FOR;
            is_kept && promise.key == name_key
        })
    }

    fn former_name(self, new_key: &str) -> Option<String> {
        let known_as = self.untold_former.unwrap_or(self.peer_key);
        (known_as != new_key).then_some(known_as)
    }
}

impl Host {
    pub fn status_without_link(&self) -> LinkStatus {
        match &self.failure {
            Some(reason) => LinkStatus::Failed {
                reason: reason.clone(),
            },
            None => LinkStatus::Waiting,
        }
    }
}

impl Hosts {
    pub fn listed(connect: &[String], accept: &[String]) -> Hosts {
        let mut hosts = Hosts::default();
        for name in connect.iter().chain(accept) {
            if hosts.get(name).is_none() {
                hosts.0.push(Host {
                    name: name.clone(),
                    greeted: None,
                    met_at: None,
                    failure: None,
                });
            }
        }
        hosts
    }

    pub fn iter(&self) -> impl Iterator<Item = &Host> {
        self.0.iter()
    }

    pub fn greeting_of(&self, host: &str) -> Option<&Greeted> {
        self.get(host)?.greeted.as_ref()
    }

    pub fn peer_key(&self, host: &str) -> Option<&str> {
        Some(&self.greeting_of(host)?.peer_key)
    }

    pub fn met_at(&self, host: &str) -> Option<IpAddr> {
        self.get(host)?.met_at
    }

    pub fn met(&mut self, host: &str, address: IpAddr) {
        if let Some(host) = self.get_mut(host) {
            host.met_at = Some(address);
        }
    }

    pub fn greeted(&mut self, host: &str, peer_key: String, address: IpAddr) {
        let Some(host) = self.get_mut(host) else {
            return;
        };
        host.failure = None;
        host.met_at = Some(address);
        let before = host.greeted.take();
        let same_machine = before.filter(|before| before.address == address);
        host.greeted = Some(Greeted {
            untold_former: same_machine.and_then(|before| before.former_name(&peer_key)),
            peer_key,
            address,
            promised: None,
        });
    }

    pub fn take_former_name(&mut self, peer_key: &str) -> Option<String> {
        let greeted = self.0.iter_mut().filter_map(|host| host.greeted.as_mut());
        let mut former_name = None;
        for greeted in greeted.filter(|greeted| greeted.peer_key == peer_key) {
            former_name = greeted.untold_former.take().or(former_name);
        }
        former_name
    }

    pub fn promise(&mut self, address: IpAddr, name_key: &str, now: Instant) {
        for host in &mut self.0 {
            let greeted = host.greeted.as_mut();
            if let Some(greeted) = greeted.filter(|greeted| greeted.address == address) {
                greeted.promised = Some(Promise {
                    key: name_key.to_string(),
                    made: now,
                });
            }
        }
    }

    pub fn linked(&mut self, peer_key: &str) {
        for host in &mut self.0 {
            let greeted = host.greeted.as_ref();
            if greeted.is_some_and(|greeted| greeted.peer_key == peer_key) {
                host.failure = None;
            }
        }
    }

    pub fn failed(&mut self, host: &str, reason: String) {
        if let Some(host) = self.get_mut(host) {
            host.failure = Some(reason);
        }
    }

    fn get(&self, name: &str) -> Option<&Host> {
        self.0.iter().find(|host| is_same(&host.name, name))
    }

    fn get_mut(&mut self, name: &str) -> Option<&mut Host> {
        self.0.iter_mut().find(|host| is_same(&host.name, name))
    }
}

fn is_same(host: &str, other: &str) -> bool {
    key_of(host) == key_of(other)
}
