use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use magic_island_protocol::DataEvent;

pub trait LoopTime: Send {
    fn now(&self) -> Instant;

    fn recv(
        &self,
        events: &Receiver<DataEvent>,
        timeout: Duration,
    ) -> Result<DataEvent, RecvTimeoutError>;
}

pub struct RealTime;

impl LoopTime for RealTime {
    fn now(&self) -> Instant {
        Instant::now()
    }

    fn recv(
        &self,
        events: &Receiver<DataEvent>,
        timeout: Duration,
    ) -> Result<DataEvent, RecvTimeoutError> {
        events.recv_timeout(timeout)
    }
}

#[cfg(test)]
mod manual;
#[cfg(test)]
pub(crate) use manual::ManualTime;
