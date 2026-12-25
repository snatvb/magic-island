use std::net::TcpStream;
use std::sync::Arc;

use super::Registry;
use crate::Outbox;

pub(crate) struct Member {
    pub(super) key: String,
    pub(super) name: String,
    pub(super) outbox: Arc<Outbox>,
    pub(super) name_found_shared: bool,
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
    pub(super) registry: &'a Registry,
    pub(super) peer_key: Option<String>,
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
    pub(super) registry: &'a Registry,
    pub(super) stream: Arc<TcpStream>,
}

impl Drop for Greeting<'_> {
    fn drop(&mut self) {
        let mut links = self.registry.links();
        links
            .greetings
            .retain(|stream| !Arc::ptr_eq(stream, &self.stream));
    }
}
