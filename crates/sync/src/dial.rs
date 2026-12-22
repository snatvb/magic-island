use std::fmt;
use std::net::{IpAddr, TcpStream};
use std::thread;
use std::time::{Duration, Instant};

use magic_island_log::log_line;

use crate::hub::{Station, Trouble};
use crate::registry::OpenedBy;
use crate::{HubTimings, Link, LinkEnd};

#[cfg(test)]
mod tests;

pub(crate) fn keep_connected(station: &Station, host: &str) {
    let mut pauses = Pauses::new(station.timings);
    let mut trouble = Trouble::default();
    let mut greeted_last = None;
    loop {
        let pause = match stay_linked(station, host, &mut greeted_last) {
            Ok(lived) => {
                trouble.over();
                pauses.after_link(lived)
            }
            Err(failure) => {
                let reason = failure.to_string();
                if trouble.is_news(&reason) {
                    log_line!("sync: cannot connect to {host}: {reason}");
                }
                pauses.after_failure(&failure)
            }
        };
        thread::sleep(pause);
    }
}

fn stay_linked(
    station: &Station,
    host: &str,
    greeted_last: &mut Option<String>,
) -> Result<Duration, Failure> {
    let registry = &station.registry;
    let mut turn = None;
    if let Some(peer) = greeted_last {
        turn = registry.dial_turn(peer);
        if turn.is_none() {
            let linked = Instant::now();
            registry.wait_until_gone(peer);
            return Ok(linked.elapsed());
        }
    }
    let (link, address) = dial(station, host)?;
    let linked = Instant::now();
    let peer = greeted_last.insert(link.peer().to_string());
    let member = registry.join(peer, address, OpenedBy::Us);
    drop(turn);
    match member {
        Some(member) => station.talk(link, &member),
        None => drop(link),
    }
    Ok(linked.elapsed())
}

fn dial(station: &Station, host: &str) -> Result<(Link, IpAddr), Failure> {
    let mut failure = Failure::NoAddress;
    for address in station.network.addresses_of(host, station.settings.port) {
        match TcpStream::connect_timeout(&address, station.timings.connect) {
            Ok(stream) => {
                let link = station.greet(stream).map_err(Failure::Link)?;
                return Ok((link, address.ip()));
            }
            Err(error) => failure = Failure::Link(LinkEnd::from(error)),
        }
    }
    Err(failure)
}

#[derive(Debug)]
enum Failure {
    NoAddress,
    Link(LinkEnd),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failure::NoAddress => write!(f, "no tailnet address with this name"),
            Failure::Link(end) => write!(f, "{end}"),
        }
    }
}

struct Pauses {
    timings: HubTimings,
    failures: usize,
}

impl Pauses {
    fn new(timings: HubTimings) -> Pauses {
        Pauses {
            timings,
            failures: 0,
        }
    }

    fn after_link(&mut self, lived: Duration) -> Duration {
        if lived >= self.timings.steady {
            self.failures = 0;
        }
        self.next_in_row()
    }

    fn after_failure(&mut self, failure: &Failure) -> Duration {
        match failure {
            Failure::Link(LinkEnd::OtherVersion(_) | LinkEnd::SameName) => self.timings.refused,
            Failure::Link(_) | Failure::NoAddress => self.next_in_row(),
        }
    }

    fn next_in_row(&mut self) -> Duration {
        let row = self.timings.retry;
        let pause = row[self.failures.min(row.len() - 1)];
        self.failures += 1;
        pause
    }
}
