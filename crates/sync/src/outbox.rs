use std::net::{Shutdown, TcpStream};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use magic_island_domain::period::UsagePeriod;
use magic_island_island::MachineLimits;
use magic_island_island::usage::UsageParts;
use magic_island_protocol::{MachineWish, ViewSettings, Wishes};
use magic_island_settings::SharedNews;
use magic_island_update::UpdateProgress;

use crate::{LinkEnd, MachineState, Message};

#[cfg(test)]
mod tests;

#[derive(Default)]
pub struct Outbox {
    contents: Mutex<Contents>,
    changed: Condvar,
}

#[derive(Default)]
struct Contents {
    view: Option<Box<ViewSettings>>,
    shared: Option<Box<SharedNews>>,
    wishes: Wishes,
    had_wishes: bool,
    update_state: Option<Option<UpdateProgress>>,
    usage_wanted: Option<UsagePeriod>,
    limits: Option<Vec<MachineLimits>>,
    state: Option<Box<MachineState>>,
    usage: Option<Box<UsageParts>>,
    closed: bool,
    connection: Option<Arc<TcpStream>>,
    end: Option<LinkEnd>,
}

impl Contents {
    fn is_empty(&self) -> bool {
        self.view.is_none()
            && self.shared.is_none()
            && self.wishes == Wishes::default()
            && self.update_state.is_none()
            && self.usage_wanted.is_none()
            && self.limits.is_none()
            && self.state.is_none()
            && self.usage.is_none()
    }

    fn take_next(&mut self) -> Option<Message> {
        if let Some(view) = self.view.take() {
            return Some(Message::View(view));
        }
        if let Some(news) = self.shared.take() {
            return Some(Message::Shared(news));
        }
        if let Some(version) = self.wishes.update.take() {
            return Some(Message::UpdateWanted(Some(version)));
        }
        if let Some(icon) = self.wishes.icon.take() {
            return Some(Message::IconWanted(Some(icon)));
        }
        if let Some(name) = self.wishes.name.take() {
            return Some(Message::NameWanted(Some(name)));
        }
        if let Some(progress) = self.update_state.take() {
            return Some(Message::UpdateState(progress));
        }
        if let Some(period) = self.usage_wanted.take() {
            return Some(Message::UsageWanted(period));
        }
        if let Some(limits) = self.limits.take() {
            return Some(Message::Limits(limits));
        }
        if let Some(state) = self.state.take() {
            return Some(Message::State(state));
        }
        self.usage.take().map(Message::Usage)
    }
}

impl Outbox {
    pub fn view(&self, view: &ViewSettings) {
        let view = Box::new(view.clone());
        self.put(|contents| contents.view = Some(view));
    }

    pub fn shared(&self, news: &SharedNews) {
        let news = Box::new(news.clone());
        self.put(|contents| contents.shared = Some(news));
    }

    pub fn want(&self, wish: MachineWish) {
        self.put(|contents| {
            contents.wishes.add(wish);
            contents.had_wishes = true;
        });
    }

    pub(crate) fn had_wishes(&self) -> bool {
        self.contents().had_wishes
    }

    pub fn update_state(&self, progress: Option<UpdateProgress>) {
        self.put(|contents| contents.update_state = Some(progress));
    }

    pub fn ask_usage(&self, period: UsagePeriod) {
        self.put(|contents| contents.usage_wanted = Some(period));
    }

    pub fn limits(&self, limits: &[MachineLimits]) {
        let limits = limits.to_vec();
        self.put(|contents| contents.limits = Some(limits));
    }

    pub fn state(&self, state: MachineState) {
        let state = Box::new(state);
        self.put(|contents| contents.state = Some(state));
    }

    pub fn usage(&self, usage: &UsageParts) {
        let usage = Box::new(usage.clone());
        self.put(|contents| contents.usage = Some(usage));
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
                contents.connection.is_some() && contents.is_empty()
            })
            .unwrap_or_else(PoisonError::into_inner);
        contents.connection.as_ref()?;
        let is_ping_due = Instant::now() >= ping_at;
        let queued = if is_ping_due {
            None
        } else {
            contents.take_next()
        };
        Some(queued.unwrap_or(Message::Ping))
    }

    fn put(&self, change: impl FnOnce(&mut Contents)) {
        change(&mut self.contents());
        self.changed.notify_all();
    }

    fn contents(&self) -> MutexGuard<'_, Contents> {
        self.contents.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
