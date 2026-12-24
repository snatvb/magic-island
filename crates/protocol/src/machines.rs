use std::time::Instant;

use magic_island_pricing::PriceSettings;
use magic_island_settings::{MachineIcon, SharedNews};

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
        icon: MachineIcon,
        takes_icon: bool,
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

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MachineCopy {
    pub name: String,
    pub prices: Option<PriceSettings>,
    pub differing_prices: usize,
    pub shared: SharedNews,
}
