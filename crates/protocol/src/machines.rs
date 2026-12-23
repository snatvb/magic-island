use std::time::Instant;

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
