use std::collections::VecDeque;
use std::net::{IpAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use magic_island_log::log_line;

use crate::LinkEnd;
use crate::hub::{Station, Trouble, reason, spawn};
use crate::registry::OpenedBy;

#[cfg(test)]
mod tests;

const MAX_INCOMING: usize = 16;
const MAX_REMEMBERED: usize = 16;
const INCOMING_THREAD: &str = "sync-incoming";

pub(crate) fn keep_listening(station: &Arc<Station>) {
    let listener = wait_for_listener(station);
    log_line!("sync: listening on port {}", station.settings.port);
    let incoming = Arc::new(Incoming::default());
    let mut trouble = Trouble::default();
    loop {
        match listener.accept() {
            Ok((stream, from)) => {
                trouble.over();
                if Arc::strong_count(&incoming) <= MAX_INCOMING {
                    let (station, incoming) = (Arc::clone(station), Arc::clone(&incoming));
                    spawn(INCOMING_THREAD, move || {
                        serve(&station, &incoming, stream, from.ip());
                    });
                }
            }
            Err(error) => {
                let reason = reason(&error);
                if trouble.is_news(&reason) {
                    log_line!("sync: cannot accept connections: {reason}");
                }
                thread::sleep(station.timings.retry[0]);
            }
        }
    }
}

fn wait_for_listener(station: &Station) -> TcpListener {
    let port = station.settings.port;
    let mut trouble = Trouble::default();
    loop {
        let reason = match station.network.listen_on(port).map(TcpListener::bind) {
            Some(Ok(listener)) => return listener,
            Some(Err(error)) => reason(&error),
            None => "no tailnet address".to_string(),
        };
        if trouble.is_news(&reason) {
            log_line!("sync: cannot listen on port {port}: {reason}");
        }
        thread::sleep(station.timings.refused);
    }
}

fn serve(station: &Station, incoming: &Incoming, stream: TcpStream, from: IpAddr) {
    if !station.network.accepts(from, &station.settings.accept) {
        incoming.report(from, &format!("refused {from}: not in accept"));
        return;
    }
    match station.greet(stream) {
        Ok(link) => {
            if let Some(member) = station.registry.join(link.peer(), from, OpenedBy::Them) {
                station.talk(link, &member);
            }
        }
        Err(end @ (LinkEnd::OtherVersion(_) | LinkEnd::SameName)) => {
            incoming.report(from, &format!("{from} cannot connect: {end}"));
        }
        Err(_) => {}
    }
}

#[derive(Default)]
struct Incoming {
    troubles: Mutex<AddressTroubles>,
}

impl Incoming {
    fn report(&self, from: IpAddr, reason: &str) {
        let mut troubles = self.troubles.lock().unwrap_or_else(PoisonError::into_inner);
        if troubles.is_news(from, reason) {
            log_line!("sync: {reason}");
        }
    }
}

#[derive(Default)]
struct AddressTroubles {
    by_address: VecDeque<(IpAddr, Trouble)>,
}

impl AddressTroubles {
    fn is_news(&mut self, from: IpAddr, reason: &str) -> bool {
        let mut known = self.by_address.iter_mut();
        if let Some((_, trouble)) = known.find(|(address, _)| *address == from) {
            return trouble.is_news(reason);
        }
        if self.by_address.len() == MAX_REMEMBERED {
            self.by_address.pop_front();
        }
        let mut trouble = Trouble::default();
        let is_news = trouble.is_news(reason);
        self.by_address.push_back((from, trouble));
        is_news
    }
}
