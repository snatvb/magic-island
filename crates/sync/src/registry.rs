use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use magic_island_protocol::ViewSettings;

use crate::Outbox;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum OpenedBy {
    Us,
    Them,
}

pub(crate) struct Registry {
    own_key: String,
    links: Mutex<Links>,
    callback_ended: Condvar,
    machine_gone: Condvar,
    dial_ended: Condvar,
}

#[derive(Default)]
struct Links {
    own_view: Option<ViewSettings>,
    live: HashMap<String, LiveLink>,
    dialled: HashSet<String>,
    shared_names: HashSet<String>,
}

struct LiveLink {
    name: String,
    opened_by: OpenedBy,
    address: IpAddr,
    outbox: Arc<Outbox>,
    in_callback: bool,
}

pub(crate) struct Member {
    key: String,
    name: String,
    outbox: Arc<Outbox>,
    name_found_shared: bool,
}

impl Member {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn outbox(&self) -> &Outbox {
        &self.outbox
    }

    pub fn name_found_shared(&self) -> bool {
        self.name_found_shared
    }
}

pub(crate) struct DialTurn<'a> {
    registry: &'a Registry,
    key: String,
}

impl Drop for DialTurn<'_> {
    fn drop(&mut self) {
        self.registry.links().dialled.remove(&self.key);
        self.registry.dial_ended.notify_all();
    }
}

impl Registry {
    pub fn new(own_name: &str) -> Registry {
        Registry {
            own_key: key_of(own_name),
            links: Mutex::default(),
            callback_ended: Condvar::new(),
            machine_gone: Condvar::new(),
            dial_ended: Condvar::new(),
        }
    }

    pub fn own_view(&self, view: ViewSettings) {
        let mut links = self.links();
        for link in links.live.values() {
            link.outbox.view(&view);
        }
        links.own_view = Some(view);
    }

    pub fn outbox(&self, peer: &str) -> Option<Arc<Outbox>> {
        let links = self.links();
        let link = links.live.get(&key_of(peer))?;
        Some(Arc::clone(&link.outbox))
    }

    pub fn join(&self, peer: &str, address: IpAddr, opened_by: OpenedBy) -> Option<Member> {
        let key = key_of(peer);
        let mut links = self.wait_while(&self.callback_ended, |links| {
            links.live.get(&key).is_some_and(|link| link.in_callback)
        });
        let name = match links.live.get(&key) {
            Some(old) if !self.is_replaced(&key, old.opened_by, opened_by) => return None,
            Some(old) => {
                old.outbox.close();
                old.name.clone()
            }
            None => peer.to_string(),
        };
        let other_machine = links
            .live
            .get(&key)
            .is_some_and(|old| old.address != address);
        let name_found_shared = other_machine && links.shared_names.insert(key.clone());
        let outbox = Arc::<Outbox>::default();
        if let Some(view) = &links.own_view {
            outbox.view(view);
        }
        links.live.insert(
            key.clone(),
            LiveLink {
                name: name.clone(),
                opened_by,
                address,
                outbox: Arc::clone(&outbox),
                in_callback: false,
            },
        );
        Some(Member {
            key,
            name,
            outbox,
            name_found_shared,
        })
    }

    pub fn while_current(&self, member: &Member, callback: impl FnOnce()) {
        if !self.enter_callback(member) {
            return;
        }
        callback();
        if let Some(link) = self.links().live.get_mut(&member.key) {
            link.in_callback = false;
        }
        self.callback_ended.notify_all();
    }

    pub fn leave(&self, member: &Member, callback: impl FnOnce()) {
        if !self.enter_callback(member) {
            return;
        }
        callback();
        self.links().live.remove(&member.key);
        self.callback_ended.notify_all();
        self.machine_gone.notify_all();
    }

    pub fn dial_turn(&self, peer: &str) -> Option<DialTurn<'_>> {
        let key = key_of(peer);
        let mut links = self.wait_while(&self.dial_ended, |links| links.dialled.contains(&key));
        if links.live.contains_key(&key) {
            return None;
        }
        links.dialled.insert(key.clone());
        Some(DialTurn {
            registry: self,
            key,
        })
    }

    pub fn wait_until_gone(&self, peer: &str) {
        let key = key_of(peer);
        drop(self.wait_while(&self.machine_gone, |links| links.live.contains_key(&key)));
    }

    fn is_replaced(&self, peer_key: &str, old: OpenedBy, new: OpenedBy) -> bool {
        let smaller_name = if self.own_key.as_str() < peer_key {
            OpenedBy::Us
        } else {
            OpenedBy::Them
        };
        old == new || new == smaller_name
    }

    fn enter_callback(&self, member: &Member) -> bool {
        let mut links = self.links();
        let current = links
            .live
            .get_mut(&member.key)
            .filter(|link| Arc::ptr_eq(&link.outbox, &member.outbox));
        match current {
            Some(link) => {
                link.in_callback = true;
                true
            }
            None => false,
        }
    }

    fn wait_while(
        &self,
        event: &Condvar,
        condition: impl Fn(&Links) -> bool,
    ) -> MutexGuard<'_, Links> {
        event
            .wait_while(self.links(), |links| condition(links))
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn links(&self) -> MutexGuard<'_, Links> {
        self.links.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub(crate) fn key_of(name: &str) -> String {
    name.trim().to_lowercase()
}
