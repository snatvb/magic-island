mod dial;
#[cfg(test)]
mod fixtures;
mod hub;
mod limits;
mod link;
mod listen;
mod merge;
mod message;
mod network;
mod outbox;
mod registry;
mod state;
mod station;
mod status;
mod tailnet;
mod view;
mod viewer;

pub use hub::{Hub, HubSettings, HubTimings, Network, PeerEvents};
pub use link::{Link, LinkEnd, LinkTimings, Received};
pub use magic_island_protocol::{HubStatus, LinkStatus, ListenerStatus, MachineStatus};
pub use merge::{Counted, Machine, merged};
pub use message::{Hello, MAX_LINE_BYTES, Message, MessageError, PROTOCOL_VERSION};
pub use network::Tailnet;
pub use outbox::Outbox;
pub use state::MachineState;
pub use tailnet::{accepted_host, host_addresses, tailnet_address};
pub use viewer::{Moment, Viewer};
