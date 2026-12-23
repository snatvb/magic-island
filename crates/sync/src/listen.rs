use std::collections::VecDeque;
use std::io::{self, ErrorKind};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::thread;
use std::time::Duration;

use magic_island_log::log_line;

use crate::dial::Pauses;
use crate::hub::Trouble;
use crate::registry::OpenedBy;
use crate::station::{Station, reason, spawn};
use crate::{HubTimings, LinkEnd};

#[cfg(test)]
mod tests;

const MAX_INCOMING: usize = 16;
const MAX_REMEMBERED: usize = 16;
const PORT_RELEASE_PAUSE: Duration = Duration::from_millis(100);
const LAST_WAKE_PAUSES: usize = 10;
const INCOMING_THREAD: &str = "sync-incoming";

pub(crate) struct OpenPort {
    address: SocketAddr,
    listener: Weak<TcpListener>,
}

pub(crate) fn keep_listening(station: &Arc<Station>) {
    let Some(listener) = wait_for_listener(station) else {
        return;
    };
    log_line!("sync: listening on port {}", station.settings.port);
    let incoming = Arc::new(Incoming::default());
    let mut trouble = Trouble::default();
    loop {
        let arrived = listener.accept();
        if station.registry.is_stopped() {
            return;
        }
        match arrived {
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
                if !station.registry.keeps_running_for(station.timings.retry[0]) {
                    return;
                }
            }
        }
    }
}

pub(crate) fn wake(port: &OpenPort) {
    let timings = HubTimings::default();
    let knock = || TcpStream::connect_timeout(&port.address, timings.connect).map(drop);
    knock_until_heard(&port.listener, timings, knock, thread::sleep);
}

fn knock_until_heard<Listener>(
    listener: &Weak<Listener>,
    timings: HubTimings,
    mut knock: impl FnMut() -> io::Result<()>,
    mut wait: impl FnMut(Duration),
) {
    let mut pauses = Pauses::new(timings);
    for _ in 0..timings.retry.len() - 1 + LAST_WAKE_PAUSES {
        if listener.strong_count() == 0 {
            return;
        }
        match knock() {
            Err(error) if error.kind() != ErrorKind::ConnectionRefused => {
                wait(pauses.next_in_row());
            }
            _ => return,
        }
    }
}

fn wait_for_listener(station: &Station) -> Option<Arc<TcpListener>> {
    let port = station.settings.port;
    let mut pauses = Pauses::new(station.timings);
    let mut trouble = Trouble::default();
    let mut may_be_released_soon = true;
    loop {
        let reason = match open_port(station) {
            Ok((listener, address)) => {
                let listener = Arc::new(listener);
                let port = OpenPort {
                    address,
                    listener: Arc::downgrade(&listener),
                };
                return station.registry.listening(port).then_some(listener);
            }
            Err(reason) => reason,
        };
        if std::mem::take(&mut may_be_released_soon) {
            if !station.registry.keeps_running_for(PORT_RELEASE_PAUSE) {
                return None;
            }
            continue;
        }
        if trouble.is_news(&reason) {
            log_line!("sync: cannot listen on port {port}: {reason}");
        }
        station.registry.cannot_listen(reason);
        if !station.registry.keeps_running_for(pauses.next_in_row()) {
            return None;
        }
    }
}

fn open_port(station: &Station) -> Result<(TcpListener, SocketAddr), String> {
    let address = station.network.listen_on(station.settings.port);
    let address = address.ok_or("no tailnet address")?;
    let listener = TcpListener::bind(address).map_err(|error| reason(&error))?;
    let address = listener.local_addr().map_err(|error| reason(&error))?;
    Ok((listener, address))
}

fn serve(station: &Station, incoming: &Incoming, stream: TcpStream, from: IpAddr) {
    let accept = &station.settings.accept;
    let Some(host) = station.network.accepted_host(from, accept) else {
        incoming.report(from, &format!("refused {from}: not in accept"));
        return;
    };
    let registry = &station.registry;
    match station.greet(stream) {
        Ok(link) => {
            let former_name = registry.greeted(&host, link.peer(), from);
            if let Some(member) = registry.join(link.peer(), link.peer_icon(), from, OpenedBy::Them)
            {
                station.talk(link, &member, former_name);
            }
        }
        Err(end @ (LinkEnd::OtherVersion(_) | LinkEnd::SameName)) => {
            incoming.report(from, &format!("{from} cannot connect: {end}"));
            registry.failed(&host, end.to_string());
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
