use std::net::IpAddr;
use std::time::Instant;

use magic_island_protocol::{MachineWish, PeerBuild, WishRefusal};
use magic_island_update::{UpdateProgress, Version};

use super::{Links, Member, Registry};
use crate::status::Host;
use crate::{Hello, Outbox};

#[cfg(test)]
mod tests;

impl Links {
    pub(super) fn build_of(&self, host: &Host, now: Instant) -> Option<PeerBuild> {
        self.builds.status(host.met_at?, now)
    }

    pub(super) fn has_a_callback_running(&self) -> bool {
        self.callbacks_without_link > 0 || self.live.values().any(|link| link.in_callback)
    }

    pub(super) fn forget_builds_met_nowhere(&mut self) {
        let hosts = &self.hosts;
        let is_met_at = |address| hosts.iter().any(|host| host.met_at == Some(address));
        self.builds.keep_only(is_met_at);
    }

    pub(super) fn learn_the_build(&mut self, peer: &Hello, address: IpAddr, outbox: &Outbox) {
        self.builds.greeted(address, peer);
        let now = Instant::now();
        if let Some(version) = self.builds.take_unsent(address, now) {
            self.builds.handed_over(address, version, now);
            outbox.want(MachineWish::Update(version));
        }
    }

    pub(super) fn want_at_the_next_meeting(
        &mut self,
        host: &str,
        wish: &MachineWish,
        now: Instant,
    ) -> Result<(), WishRefusal> {
        let met_at = self.hosts.met_at(host);
        let is_taken = match (wish, met_at) {
            (MachineWish::Update(version), Some(address)) => {
                self.builds.ask_later(address, *version, now)
            }
            _ => false,
        };
        is_taken.then_some(()).ok_or(WishRefusal::NotReachable)
    }
}

impl Registry {
    pub fn own_update(&self, progress: Option<UpdateProgress>) {
        let mut links = self.links();
        if links.own_update == progress {
            return;
        }
        links.own_update = progress;
        for link in links.live.values() {
            link.tell_update(progress);
        }
    }

    pub fn present_update(&self) -> Option<UpdateProgress> {
        self.links().own_update
    }

    pub fn tell_update_newer_than(&self, told: Option<UpdateProgress>, member: &Member) {
        let links = self.links();
        if links.own_update != told
            && let Some(link) = links.live.get(&member.key)
        {
            link.tell_update(links.own_update);
        }
    }

    pub fn update_told(&self, member: &Member, progress: Option<UpdateProgress>) {
        let mut links = self.links();
        if let Some(address) = links.live.get(&member.key).map(|link| link.address) {
            links.builds.told(address, progress);
        }
    }

    pub fn met_other_protocol(
        &self,
        host: &str,
        peer: &Hello,
        address: IpAddr,
        now: Instant,
    ) -> Option<Version> {
        let mut links = self.links();
        links.hosts.met(host, address);
        links.forget_builds_met_nowhere();
        links.builds.greeted(address, peer);
        links.builds.take_unsent(address, now)
    }

    pub fn wish_is_sent(&self, address: IpAddr, version: Version, now: Instant) {
        self.links().builds.handed_over(address, version, now);
    }

    pub fn wish_is_not_sent(&self, address: IpAddr, version: Version) {
        self.links().builds.keep_for_later(address, version);
    }

    pub fn is_first_refusal_to(&self, asker: IpAddr) -> bool {
        self.links().refused_askers.insert(asker)
    }

    pub fn while_running(&self, callback: impl FnOnce()) {
        let mut links = self.links();
        if links.is_stopped() {
            return;
        }
        links.callbacks_without_link += 1;
        drop(links);
        callback();
        self.links().callbacks_without_link -= 1;
        self.callback_ended.notify_all();
    }
}
