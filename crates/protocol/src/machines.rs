use std::time::Instant;

use magic_island_pricing::PriceSettings;
use magic_island_settings::{MachineIcon, SharedNews, SyncSettings};
use magic_island_update::{UpdateProgress, Version};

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
    pub build: Option<PeerBuild>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeerBuild {
    pub version: Version,
    pub takes_update: bool,
    pub speaks_other_protocol: bool,
    pub progress: Option<UpdateProgress>,
    pub asked: Option<AskedUpdate>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AskedUpdate {
    pub version: Version,
    pub is_overdue: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkStatus {
    Waiting,
    Connected {
        name: String,
        icon: MachineIcon,
        takes_icon: bool,
        takes_name: bool,
        renaming_to: Option<String>,
        last_change: Option<Instant>,
    },
    Failed {
        reason: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MachineWish {
    Icon(MachineIcon),
    Name(String),
    Update(Version),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wishes {
    pub icon: Option<MachineIcon>,
    pub name: Option<String>,
    pub update: Option<Version>,
}

impl Wishes {
    pub fn add(&mut self, wish: MachineWish) {
        match wish {
            MachineWish::Icon(icon) => self.icon = Some(icon),
            MachineWish::Name(name) => self.name = Some(name),
            MachineWish::Update(version) => self.update = self.update.max(Some(version)),
        }
    }

    pub fn apply_to(&self, sync: &mut SyncSettings) {
        if let Some(icon) = self.icon {
            sync.icon = Some(icon);
        }
        if let Some(name) = &self.name {
            sync.name = Some(name.clone());
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WishRefusal {
    Taken,
    NotReachable,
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

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MachineCopy {
    pub name: String,
    pub prices: Option<PriceSettings>,
    pub differing_prices: usize,
    pub shared: SharedNews,
}
