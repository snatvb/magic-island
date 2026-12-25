use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use magic_island_protocol::{LinkStatus, MachineWish};
use magic_island_settings::MachineIcon;
use magic_island_update::{UpdateProgress, Version};

use super::OpenedBy;
use crate::{Hello, Outbox};

const RENAMING_SHOWN_FOR: Duration = Duration::from_secs(10);

pub(super) struct LiveLink {
    pub name: String,
    pub opened_by: OpenedBy,
    pub address: IpAddr,
    pub outbox: Arc<Outbox>,
    pub in_callback: bool,
    pub last_change: Option<Instant>,
    icon: MachineIcon,
    takes_icon: bool,
    takes_name: bool,
    app: Option<Version>,
    takes_update: bool,
    renaming: Option<Renaming>,
}

struct Renaming {
    to: String,
    asked: Instant,
}

impl LiveLink {
    pub fn new(
        name: String,
        peer: &Hello,
        address: IpAddr,
        opened_by: OpenedBy,
        outbox: Arc<Outbox>,
    ) -> LiveLink {
        LiveLink {
            name,
            opened_by,
            address,
            outbox,
            in_callback: false,
            last_change: None,
            icon: peer.icon,
            takes_icon: peer.takes_icon,
            takes_name: peer.takes_name,
            app: peer.app,
            takes_update: peer.takes_update,
            renaming: None,
        }
    }

    pub fn status(&self, now: Instant) -> LinkStatus {
        let is_fresh = |renaming: &&Renaming| {
            now.saturating_duration_since(renaming.asked) < RENAMING_SHOWN_FOR
        };
        let renaming = self.renaming.as_ref().filter(is_fresh);
        LinkStatus::Connected {
            name: self.name.clone(),
            icon: self.icon,
            takes_icon: self.takes_icon,
            takes_name: self.takes_name,
            renaming_to: renaming.map(|renaming| renaming.to.clone()),
            last_change: self.last_change,
        }
    }

    pub fn takes(&self, wish: &MachineWish) -> bool {
        match wish {
            MachineWish::Icon(_) => self.takes_icon,
            MachineWish::Name(_) => self.takes_name,
            MachineWish::Update(version) => {
                self.takes_update && self.app.is_some_and(|app| app < *version)
            }
        }
    }

    pub fn tell_update(&self, progress: Option<UpdateProgress>) {
        if self.app.is_some() {
            self.outbox.update_state(progress);
        }
    }

    pub fn want(&mut self, wish: MachineWish, now: Instant) {
        match &wish {
            MachineWish::Icon(icon) => self.icon = *icon,
            MachineWish::Name(name) if *name == self.name => {
                if self.renaming.take().is_none() {
                    return;
                }
            }
            MachineWish::Name(name) => {
                self.renaming = Some(Renaming {
                    to: name.clone(),
                    asked: now,
                });
            }
            MachineWish::Update(_) => {}
        }
        self.outbox.want(wish);
    }
}
