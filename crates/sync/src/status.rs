use std::net::IpAddr;

use magic_island_protocol::LinkStatus;

use crate::registry::key_of;

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(crate) struct Hosts(Vec<Host>);

pub(crate) struct Host {
    pub name: String,
    pub greeted: Option<Greeted>,
    failure: Option<String>,
}

pub(crate) struct Greeted {
    pub peer_key: String,
    pub address: IpAddr,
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

    pub fn greeted(&mut self, host: &str, peer_key: String, address: IpAddr) -> Option<String> {
        let host = self.get_mut(host)?;
        host.failure = None;
        let is_renamed =
            |before: &Greeted| before.address == address && before.peer_key != peer_key;
        let former = host.greeted.take().filter(is_renamed);
        host.greeted = Some(Greeted { peer_key, address });
        former.map(|before| before.peer_key)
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
