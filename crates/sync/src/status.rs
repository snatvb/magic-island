use std::time::Instant;

use crate::registry::key_of;

#[cfg(test)]
mod tests;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HubStatus {
    pub machines: Vec<MachineStatus>,
    pub listener: ListenerStatus,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MachineStatus {
    pub host: String,
    pub link: LinkStatus,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkStatus {
    Waiting,
    Connected {
        name: String,
        last_change: Option<Instant>,
    },
    Failed {
        reason: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ListenerStatus {
    #[default]
    Off,
    Waiting,
    Listening,
    Failed {
        reason: String,
    },
}

#[derive(Default)]
pub(crate) struct Hosts(Vec<Host>);

pub(crate) struct Host {
    pub name: String,
    pub peer_key: Option<String>,
    failure: Option<String>,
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
                    peer_key: None,
                    failure: None,
                });
            }
        }
        hosts
    }

    pub fn iter(&self) -> impl Iterator<Item = &Host> {
        self.0.iter()
    }

    pub fn peer_key(&self, host: &str) -> Option<&str> {
        self.get(host)?.peer_key.as_deref()
    }

    pub fn greeted(&mut self, host: &str, peer_key: String) {
        if let Some(host) = self.get_mut(host) {
            host.peer_key = Some(peer_key);
            host.failure = None;
        }
    }

    pub fn linked(&mut self, peer_key: &str) {
        for host in &mut self.0 {
            if host.peer_key.as_deref() == Some(peer_key) {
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
