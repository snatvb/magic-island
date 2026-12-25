use std::fmt;
use std::net::{IpAddr, TcpStream};
use std::time::{Duration, Instant};

use magic_island_log::log_line;

use crate::hub::Trouble;
use crate::registry::OpenedBy;
use crate::station::Station;
use crate::{HubTimings, Link, LinkEnd};

#[cfg(test)]
mod tests;

pub(crate) fn keep_connected(station: &Station, host: &str) {
    let registry = &station.registry;
    let mut pauses = Pauses::new(station.timings);
    let mut trouble = Trouble::default();
    loop {
        let pause = match stay_linked(station, host) {
            Ok(ended) => {
                trouble.over();
                pauses.after_link(&ended)
            }
            Err(failure) => {
                if registry.is_stopped() {
                    return;
                }
                let reason = failure.to_string();
                if trouble.is_news(&reason) {
                    log_line!("sync: cannot connect to {host}: {reason}");
                }
                registry.failed(host, reason);
                pauses.after_failure(&failure)
            }
        };
        if !registry.keeps_running_for(pause) {
            return;
        }
    }
}

struct EndedLink {
    lived: Duration,
    we_asked_for_a_new_look: bool,
}

fn stay_linked(station: &Station, host: &str) -> Result<EndedLink, Failure> {
    let registry = &station.registry;
    let Some(turn) = registry.dial_turn(host) else {
        let linked = Instant::now();
        registry.wait_until_gone(host);
        return Ok(EndedLink {
            lived: linked.elapsed(),
            we_asked_for_a_new_look: false,
        });
    };
    let (link, address) = dial(station, host)?;
    let linked = Instant::now();
    registry.greeted(host, link.peer(), address);
    let member = registry.join(link.peer_hello(), address, OpenedBy::Us);
    drop(turn);
    match &member {
        Some(member) => station.talk(link, member),
        None => drop(link),
    }
    Ok(EndedLink {
        lived: linked.elapsed(),
        we_asked_for_a_new_look: member.is_some_and(|member| member.outbox().had_wishes()),
    })
}

fn dial(station: &Station, host: &str) -> Result<(Link, IpAddr), Failure> {
    let mut failure = Failure::NoAddress;
    for address in station.network.addresses_of(host, station.settings.port) {
        if station.registry.is_stopped() {
            return Err(Failure::Link(LinkEnd::Stopped));
        }
        match TcpStream::connect_timeout(&address, station.timings.connect) {
            Ok(stream) => {
                let link = station
                    .greet(stream, host, address.ip())
                    .map_err(Failure::Link)?;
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
            Failure::NoAddress => {
                write!(f, "not found in Tailscale; add it by its name there")
            }
            Failure::Link(end) => write!(f, "{end}"),
        }
    }
}

pub(crate) struct Pauses {
    timings: HubTimings,
    failures: usize,
}

impl Pauses {
    pub fn new(timings: HubTimings) -> Pauses {
        Pauses {
            timings,
            failures: 0,
        }
    }

    fn after_link(&mut self, ended: &EndedLink) -> Duration {
        if ended.lived >= self.timings.steady || ended.we_asked_for_a_new_look {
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

    pub fn next_in_row(&mut self) -> Duration {
        let row = self.timings.retry;
        let pause = row[self.failures.min(row.len() - 1)];
        self.failures += 1;
        pause
    }
}
