use std::net::{Shutdown, TcpStream};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use magic_island_protocol::ViewSettings;

use crate::{LinkEnd, MachineState, Message};

#[derive(Default)]
pub struct Outbox {
    contents: Mutex<Contents>,
    changed: Condvar,
}

#[derive(Default)]
struct Contents {
    view: Option<Box<ViewSettings>>,
    state: Option<Box<MachineState>>,
    closed: bool,
    connection: Option<Arc<TcpStream>>,
    end: Option<LinkEnd>,
}

impl Outbox {
    pub fn view(&self, view: &ViewSettings) {
        let view = Box::new(view.clone());
        self.put(|contents| contents.view = Some(view));
    }

    pub fn state(&self, state: &MachineState) {
        let state = Box::new(state.clone());
        self.put(|contents| contents.state = Some(state));
    }

    pub fn close(&self) {
        self.contents().closed = true;
        self.disconnect(LinkEnd::Stopped);
    }

    pub(crate) fn connect(&self, connection: Arc<TcpStream>) -> bool {
        let mut contents = self.contents();
        if contents.closed {
            return false;
        }
        contents.connection = Some(connection);
        true
    }

    pub(crate) fn disconnect(&self, end: LinkEnd) {
        let mut contents = self.contents();
        if let Some(connection) = contents.connection.take() {
            let _ = connection.shutdown(Shutdown::Both);
            contents.end = Some(end);
            self.changed.notify_all();
        }
    }

    pub(crate) fn take_end(&self) -> Option<LinkEnd> {
        self.contents().end.take()
    }

    pub(crate) fn next(&self, ping_at: Instant) -> Option<Message> {
        let time_to_ping = ping_at.saturating_duration_since(Instant::now());
        let (mut contents, _) = self
            .changed
            .wait_timeout_while(self.contents(), time_to_ping, |contents| {
                contents.connection.is_some() && contents.view.is_none() && contents.state.is_none()
            })
            .unwrap_or_else(PoisonError::into_inner);
        contents.connection.as_ref()?;
        let view = contents.view.take().map(Message::View);
        let newest = view.or_else(|| contents.state.take().map(Message::State));
        Some(newest.unwrap_or(Message::Ping))
    }

    fn put(&self, change: impl FnOnce(&mut Contents)) {
        change(&mut self.contents());
        self.changed.notify_all();
    }

    fn contents(&self) -> MutexGuard<'_, Contents> {
        self.contents.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
