use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Shutdown, TcpStream};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use magic_island_protocol::{MachineWish, ViewSettings, WishRefusal};
use magic_island_settings::SharedNews;

use crate::listen::OpenPort;
use crate::status::{Greeted, Host, Hosts};
use crate::{Hello, HubSettings, HubStatus, LinkStatus, ListenerStatus, MachineStatus, Outbox};

use live::LiveLink;

mod live;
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
    hub_stopped: Condvar,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    New,
    Running,
    Stopped,
}

#[derive(Default)]
struct Links {
    phase: Phase,
    own_view: Option<ViewSettings>,
    own_shared: Option<SharedNews>,
    live: HashMap<String, LiveLink>,
    dialled: HashSet<String>,
    shared_names: HashSet<String>,
    hosts: Hosts,
    greetings: Vec<Arc<TcpStream>>,
    listener: ListenerStatus,
    open_port: Option<OpenPort>,
}

impl Links {
    fn is_stopped(&self) -> bool {
        self.phase == Phase::Stopped
    }

    fn link_to(&self, host: &str) -> Option<&LiveLink> {
        self.live.get(self.hosts.peer_key(host)?)
    }

    fn status_of(&self, host: &Host, now: Instant) -> LinkStatus {
        let Some(greeted) = &host.greeted else {
            return host.status_without_link();
        };
        if let Some(link) = self.link_from(greeted) {
            return link.status(now);
        }
        match self.live.get(&greeted.peer_key) {
            Some(link) => LinkStatus::Failed {
                reason: format!("two machines are called {}, rename one", link.name),
            },
            None => host.status_without_link(),
        }
    }

    fn is_name_of_another(&self, name_key: &str, link: &LiveLink, now: Instant) -> bool {
        if name_key == key_of(&link.name) {
            return false;
        }
        let greeted = self.hosts.iter().filter_map(|host| host.greeted.as_ref());
        let mut others = greeted.filter(|greeted| greeted.address != link.address);
        self.live.contains_key(name_key) || others.any(|other| other.is_called(name_key, now))
    }

    fn link_from(&self, greeted: &Greeted) -> Option<&LiveLink> {
        let is_from_there = |link: &&LiveLink| link.address == greeted.address;
        let under_its_name = self.live.get(&greeted.peer_key).filter(is_from_there);
        under_its_name.or_else(|| {
            let links = self.live.values().filter(is_from_there);
            links.min_by(|one, other| one.name.cmp(&other.name))
        })
    }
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
    peer_key: Option<String>,
}

impl Drop for DialTurn<'_> {
    fn drop(&mut self) {
        if let Some(key) = &self.peer_key {
            self.registry.links().dialled.remove(key);
            self.registry.dial_ended.notify_all();
        }
    }
}

pub(crate) struct Greeting<'a> {
    registry: &'a Registry,
    stream: Arc<TcpStream>,
}

impl Drop for Greeting<'_> {
    fn drop(&mut self) {
        let mut links = self.registry.links();
        links
            .greetings
            .retain(|stream| !Arc::ptr_eq(stream, &self.stream));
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
            hub_stopped: Condvar::new(),
        }
    }

    pub fn for_machines(settings: &HubSettings) -> Registry {
        let listener = if settings.accept.is_empty() {
            ListenerStatus::Off
        } else {
            ListenerStatus::Waiting
        };
        Registry {
            links: Mutex::new(Links {
                hosts: Hosts::listed(&settings.connect, &settings.accept),
                listener,
                ..Links::default()
            }),
            ..Registry::new(&settings.name)
        }
    }

    pub fn start(&self) -> bool {
        let mut links = self.links();
        let is_new = links.phase == Phase::New;
        if is_new {
            links.phase = Phase::Running;
        }
        is_new
    }

    pub fn stop(&self) -> Option<OpenPort> {
        let mut links = self.links();
        if links.phase != Phase::Running {
            return None;
        }
        links.phase = Phase::Stopped;
        links.listener = ListenerStatus::Off;
        for link in links.live.values() {
            link.outbox.close();
        }
        for stream in &links.greetings {
            let _ = stream.shutdown(Shutdown::Both);
        }
        for event in [
            &self.callback_ended,
            &self.machine_gone,
            &self.dial_ended,
            &self.hub_stopped,
        ] {
            event.notify_all();
        }
        links.open_port.take()
    }

    pub fn wait_for_callbacks(&self) {
        let mut links = self
            .callback_ended
            .wait_while(self.links(), |links| {
                links.is_stopped() && links.live.values().any(|link| link.in_callback)
            })
            .unwrap_or_else(PoisonError::into_inner);
        if links.is_stopped() {
            links.live.clear();
        }
    }

    pub fn is_stopped(&self) -> bool {
        self.links().is_stopped()
    }

    pub fn keeps_running_for(&self, pause: Duration) -> bool {
        let (links, _) = self
            .hub_stopped
            .wait_timeout_while(self.links(), pause, |links| !links.is_stopped())
            .unwrap_or_else(PoisonError::into_inner);
        !links.is_stopped()
    }

    pub fn status(&self, now: Instant) -> HubStatus {
        let links = self.links();
        let machines = links.hosts.iter().map(|host| MachineStatus {
            host: host.name.clone(),
            link: links.status_of(host, now),
        });
        HubStatus {
            machines: machines.collect(),
            listener: links.listener.clone(),
        }
    }

    pub fn listening(&self, port: OpenPort) -> bool {
        let mut links = self.links();
        if links.is_stopped() {
            return false;
        }
        links.listener = ListenerStatus::Listening;
        links.open_port = Some(port);
        true
    }

    pub fn cannot_listen(&self, reason: String) {
        let mut links = self.links();
        if !links.is_stopped() {
            links.listener = ListenerStatus::Failed { reason };
        }
    }

    pub fn greeting(&self, stream: TcpStream) -> Option<Greeting<'_>> {
        let mut links = self.links();
        if links.is_stopped() {
            return None;
        }
        let stream = Arc::new(stream);
        links.greetings.push(Arc::clone(&stream));
        Some(Greeting {
            registry: self,
            stream,
        })
    }

    pub fn greeted(&self, host: &str, peer: &str, address: IpAddr) {
        self.links().hosts.greeted(host, key_of(peer), address);
    }

    pub fn take_former_name(&self, member: &Member) -> Option<String> {
        self.links().hosts.take_former_name(&member.key)
    }

    pub fn failed(&self, host: &str, reason: String) {
        let mut links = self.links();
        if links.link_to(host).is_none() {
            links.hosts.failed(host, reason);
        }
    }

    pub fn state_arrived(&self, member: &Member) {
        if let Some(link) = self.links().live.get_mut(&member.key) {
            link.last_change = Some(Instant::now());
        }
    }

    pub fn own_view(&self, view: ViewSettings) {
        let mut links = self.links();
        for link in links.live.values() {
            link.outbox.view(&view);
        }
        links.own_view = Some(view);
    }

    pub fn own_shared(&self, news: SharedNews) {
        let mut links = self.links();
        for link in links.live.values() {
            link.outbox.shared(&news);
        }
        links.own_shared = Some(news);
    }

    pub fn want(&self, host: &str, wish: MachineWish, now: Instant) -> Result<(), WishRefusal> {
        let wish = without_outer_spaces(wish);
        let mut links = self.links();
        let greeted = links.hosts.greeting_of(host);
        let link = greeted
            .and_then(|greeted| links.link_from(greeted))
            .filter(|link| link.takes(&wish))
            .ok_or(WishRefusal::NotReachable)?;
        let (key, address) = (key_of(&link.name), link.address);
        if let MachineWish::Name(name) = &wish {
            let name_key = key_of(name);
            if name_key == self.own_key || links.is_name_of_another(&name_key, link, now) {
                return Err(WishRefusal::Taken);
            }
            links.hosts.promise(address, &name_key, now);
        }
        if let Some(link) = links.live.get_mut(&key) {
            link.want(wish, now);
        }
        Ok(())
    }

    pub fn is_linked_to(&self, name: &str) -> bool {
        self.links().live.contains_key(&key_of(name))
    }

    pub fn outbox(&self, peer: &str) -> Option<Arc<Outbox>> {
        let links = self.links();
        let link = links.live.get(&key_of(peer))?;
        Some(Arc::clone(&link.outbox))
    }

    pub fn outboxes(&self) -> Vec<Arc<Outbox>> {
        let links = self.links();
        let outboxes = links.live.values().map(|link| Arc::clone(&link.outbox));
        outboxes.collect()
    }

    pub fn join(&self, peer: &Hello, address: IpAddr, opened_by: OpenedBy) -> Option<Member> {
        let key = key_of(&peer.name);
        let mut links = self.wait_while(&self.callback_ended, |links| {
            links.live.get(&key).is_some_and(|link| link.in_callback)
        });
        if links.is_stopped() {
            return None;
        }
        let last_change = links.live.get(&key).and_then(|old| old.last_change);
        let name = match links.live.get(&key) {
            Some(old) if !self.is_replaced(&key, old.opened_by, opened_by) => return None,
            Some(old) => {
                old.outbox.close();
                old.name.clone()
            }
            None => peer.name.clone(),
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
        if let Some(news) = &links.own_shared {
            outbox.shared(news);
        }
        let mut link = LiveLink::new(name.clone(), peer, address, opened_by, Arc::clone(&outbox));
        link.last_change = last_change;
        links.live.insert(key.clone(), link);
        links.hosts.linked(&key);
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

    pub fn dial_turn(&self, host: &str) -> Option<DialTurn<'_>> {
        let mut links = self.wait_while(&self.dial_ended, |links| {
            let peer_key = links.hosts.peer_key(host);
            peer_key.is_some_and(|key| links.dialled.contains(key))
        });
        if links.is_stopped() || links.link_to(host).is_some() {
            return None;
        }
        let peer_key = links.hosts.peer_key(host).map(str::to_string);
        links.dialled.extend(peer_key.clone());
        Some(DialTurn {
            registry: self,
            peer_key,
        })
    }

    pub fn wait_until_gone(&self, host: &str) {
        drop(self.wait_while(&self.machine_gone, |links| links.link_to(host).is_some()));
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
        if links.is_stopped() {
            return false;
        }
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
            .wait_while(self.links(), |links| {
                !links.is_stopped() && condition(links)
            })
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn links(&self) -> MutexGuard<'_, Links> {
        self.links.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn without_outer_spaces(wish: MachineWish) -> MachineWish {
    match wish {
        MachineWish::Name(name) => MachineWish::Name(name.trim().to_string()),
        MachineWish::Icon(_) => wish,
    }
}

pub(crate) fn key_of(name: &str) -> String {
    name.trim().to_lowercase()
}
