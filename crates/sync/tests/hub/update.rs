use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::{Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use magic_island_domain::period::UsagePeriod;
use magic_island_protocol::{MachineUpdate, MachineWish, PeerBuild, WishRefusal, machine_update};
use magic_island_sync::{Hub, LinkStatus};
use magic_island_update::{UpdateFailure, UpdateProgress, UpdateStep, Version};

use super::support::*;

mod exchange;
mod parting;

const HELLO_OF_MAC: &str = r#"{"hello":{"version":3,"name":"mac","icon":"server","takes_icon":true,"takes_name":true,"app":"0.14.1","takes_update":true,"update":null}}"#;
const HELLO_OF_AN_OLDER_PC: &str = r#"{"hello":{"version":3,"name":"pc","icon":"desktop","takes_icon":true,"takes_name":true,"app":"0.14.0","takes_update":true,"update":null}}"#;
const HELLO_WITH_ANOTHER_PROTOCOL: &str = r#"{"hello":{"version":2,"name":"pc","icon":"desktop","takes_icon":true,"takes_name":true,"app":"0.14.0","takes_update":true,"update":null}}"#;
const HELLO_OF_0_13_0: &str =
    r#"{"hello":{"version":3,"name":"pc","icon":"desktop","takes_icon":true,"takes_name":true}}"#;
const WISH: &str = r#"{"update_wanted":{"version":"0.14.1"}}"#;
const WISH_FOR_US: &str = r#"{"update_wanted":{"version":"0.14.2"}}"#;
const OLDER_THERE: &str = "the other machine has an older Magic Island, update it";

fn v(text: &str) -> Version {
    Version::parse(text).unwrap()
}

fn update_to(version: &str) -> MachineWish {
    MachineWish::Update(v(version))
}

fn asks(peer: &str, version: &str) -> Event {
    Event::Wanted(peer.to_string(), update_to(version))
}

fn progress(version: &str, step: UpdateStep) -> Option<UpdateProgress> {
    let version = v(version);
    Some(UpdateProgress { version, step })
}

fn build_of(island: &Island, host: &str) -> Option<PeerBuild> {
    let machines = island.hub.status().machines;
    let row = machines.into_iter().find(|row| row.host == host);
    row.unwrap().build
}

fn is_connected(island: &Island, host: &str) -> bool {
    matches!(island.link_of(host), LinkStatus::Connected { .. })
}

fn mac() -> Setup {
    let mut setup = Setup::new("mac");
    setup.version = v("0.14.1");
    setup.takes_update = true;
    setup
}

struct Wire {
    reader: BufReader<TcpStream>,
    stream: TcpStream,
}

impl Wire {
    fn greets(stream: TcpStream, hello: &str) -> Wire {
        let mut wire = Wire {
            reader: BufReader::new(stream.try_clone().unwrap()),
            stream,
        };
        wire.says(hello);
        wire
    }

    fn says(&mut self, line: &str) {
        writeln!(self.stream, "{line}").unwrap();
    }

    fn hears(&mut self) -> Option<String> {
        let mut line = String::new();
        let read = self.reader.read_line(&mut line).unwrap_or(0);
        (read > 0).then(|| line.trim_end().to_string())
    }

    fn hears_until_the_end(&mut self) -> Vec<String> {
        std::iter::from_fn(|| self.hears()).collect()
    }
}

struct Way {
    island: Island,
    dialled: Option<TcpListener>,
    port: SocketAddr,
    host: &'static str,
}

impl Way {
    fn both(setup: impl Fn() -> Setup) -> [Way; 2] {
        let (host, address) = peer_host();
        let port = local_listener().local_addr().unwrap();
        [
            Way {
                island: setup().dials("pc-host", address).start(),
                dialled: Some(host),
                port,
                host: "pc-host",
            },
            Way {
                island: setup().listens_on(port).start(),
                dialled: None,
                port,
                host: "any",
            },
        ]
    }

    fn stream(&self) -> TcpStream {
        match &self.dialled {
            Some(host) => dialled(host),
            None => self.incoming(),
        }
    }

    fn incoming(&self) -> TcpStream {
        self.island.wait_until_it_listens();
        let stream = TcpStream::connect(self.port).unwrap();
        stream.set_read_timeout(Some(PATIENCE)).unwrap();
        stream
    }

    fn wants(&self, version: &str) -> Result<(), WishRefusal> {
        self.island.hub.want(self.host, update_to(version))
    }
}
