#[cfg(test)]
mod fixtures;
mod merge;
mod message;
mod state;
mod tailnet;
mod view;

pub use merge::merged;
pub use message::{Hello, MAX_LINE_BYTES, Message, MessageError, PROTOCOL_VERSION};
pub use state::MachineState;
pub use tailnet::{accepted_host, host_addresses, tailnet_address};
