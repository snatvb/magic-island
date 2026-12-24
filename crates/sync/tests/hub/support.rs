use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use magic_island_domain::period::{Period, UsagePeriod};
use magic_island_island::usage::UsageParts;
use magic_island_island::{IslandSnapshot, MachineLimits};
use magic_island_protocol::ViewSettings;
use magic_island_settings::{MachineIcon, SharedNews};
use magic_island_sync::{
    Hub, HubSettings, HubTimings, LinkStatus, LinkTimings, ListenerStatus, Message, Network,
    PeerEvents,
};

pub const PATIENCE: Duration = Duration::from_secs(20);
pub const QUIET: Duration = Duration::from_millis(300);
const POLL: Duration = Duration::from_millis(5);
pub const LONG: Duration = Duration::from_secs(60);
const PORT: u16 = 4711;

pub const TIMINGS: HubTimings = HubTimings {
    link: LinkTimings {
        greeting: LONG,
        ping: LONG,
        silence: LONG,
    },
    connect: Duration::from_secs(5),
    retry: [Duration::from_millis(20); 5],
    refused: Duration::from_millis(10),
    steady: LONG,
};

pub fn eventually(what: &str, mut happened: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !happened() {
        assert!(Instant::now() < deadline, "never happened: {what}");
        thread::sleep(POLL);
    }
}

pub fn assert_stays<T: PartialEq + std::fmt::Debug>(observed: impl Fn() -> T) {
    let before = observed();
    thread::sleep(QUIET);
    assert_eq!(observed(), before);
}

pub fn local_listener() -> TcpListener {
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap()
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    View(String, Period),
    Shared(String, SharedNews),
    Limits(String, Vec<MachineLimits>),
    State(String, f64),
    IconWanted(String, MachineIcon),
    UsageWanted(String, UsagePeriod),
    Usage(String, UsageParts),
    Left(String),
}

type Reaction = Box<dyn Fn(&Hub, &Event) + Send + Sync>;

pub struct Events {
    hub: Hub,
    reaction: Reaction,
    seen: Mutex<Vec<Event>>,
    pub joined: Mutex<Vec<(String, MachineIcon, usize)>>,
    pub former_names: Mutex<Vec<String>>,
}

impl Events {
    pub fn all(&self) -> Vec<Event> {
        self.seen.lock().unwrap().clone()
    }

    pub fn wait_for(&self, event: &Event) {
        eventually(&format!("{event:?}"), || self.all().contains(event));
    }

    pub fn left_count(&self) -> usize {
        let is_left = |event: &&Event| matches!(event, Event::Left(_));
        self.all().iter().filter(is_left).count()
    }

    fn add(&self, event: Event) {
        (self.reaction)(&self.hub, &event);
        self.seen.lock().unwrap().push(event);
    }
}

impl PeerEvents for Events {
    fn joined(&self, peer: &str, icon: MachineIcon, former_name: Option<&str>) {
        let mut former_names = self.former_names.lock().unwrap();
        former_names.extend(former_name.map(str::to_string));
        let events_before = self.all().len();
        let mut joined = self.joined.lock().unwrap();
        joined.push((peer.to_string(), icon, events_before));
    }

    fn view(&self, peer: &str, view: ViewSettings) {
        self.add(Event::View(peer.to_string(), view.period));
    }

    fn shared(&self, peer: &str, news: SharedNews) {
        self.add(Event::Shared(peer.to_string(), news));
    }

    fn limits(&self, peer: &str, limits: Vec<MachineLimits>) {
        self.add(Event::Limits(peer.to_string(), limits));
    }

    fn state(&self, peer: &str, snapshot: IslandSnapshot) {
        self.add(Event::State(peer.to_string(), snapshot.today_usd));
    }

    fn icon_wanted(&self, peer: &str, icon: MachineIcon) {
        self.add(Event::IconWanted(peer.to_string(), icon));
    }

    fn usage_wanted(&self, peer: &str, period: UsagePeriod) {
        self.add(Event::UsageWanted(peer.to_string(), period));
    }

    fn usage(&self, peer: &str, usage: UsageParts) {
        self.add(Event::Usage(peer.to_string(), usage));
    }

    fn left(&self, peer: &str) {
        self.add(Event::Left(peer.to_string()));
    }
}

pub struct Relay {
    pub address: SocketAddr,
    pub opened: AtomicUsize,
    pub open: AtomicUsize,
    target: Mutex<Option<SocketAddr>>,
}

impl Relay {
    pub fn start() -> Arc<Relay> {
        let listener = local_listener();
        let relay = Arc::new(Relay {
            address: listener.local_addr().unwrap(),
            opened: AtomicUsize::new(0),
            open: AtomicUsize::new(0),
            target: Mutex::new(None),
        });
        let accepting = Arc::clone(&relay);
        thread::spawn(move || {
            for near in listener.incoming() {
                let target = *accepting.target.lock().unwrap();
                if let Some(Ok(far)) = target.map(TcpStream::connect) {
                    accepting.join(near.unwrap(), far);
                }
            }
        });
        relay
    }

    pub fn counts(&self) -> (usize, usize) {
        (self.opened.load(SeqCst), self.open.load(SeqCst))
    }

    fn join(self: &Arc<Relay>, near: TcpStream, far: TcpStream) {
        self.opened.fetch_add(1, SeqCst);
        self.open.fetch_add(1, SeqCst);
        let closed = Arc::new(AtomicBool::new(false));
        for (from, to) in [(&near, &far), (&far, &near)] {
            let (relay, closed) = (Arc::clone(self), Arc::clone(&closed));
            let (mut from, mut to) = (from.try_clone().unwrap(), to.try_clone().unwrap());
            to.set_nodelay(true).unwrap();
            thread::spawn(move || {
                let _ = io::copy(&mut from, &mut to);
                if !closed.swap(true, SeqCst) {
                    relay.open.fetch_sub(1, SeqCst);
                }
                let _ = from.shutdown(Shutdown::Both);
                let _ = to.shutdown(Shutdown::Both);
            });
        }
    }
}

#[derive(Default)]
pub struct TestNetwork {
    pub hosts: Vec<(&'static str, SocketAddr)>,
    pub own: Option<Arc<Relay>>,
    pub port_address: Option<SocketAddr>,
    pub without_address: usize,
    pub refuses: bool,
    pub slow_checks: usize,
    pub slow_checks_end: AtomicBool,
    pub checks: AtomicUsize,
    pub listens: AtomicUsize,
    pub lookups: AtomicUsize,
    pub hosts_are_lost: AtomicBool,
    pub lookup_is_slow: AtomicBool,
}

impl Network for TestNetwork {
    fn listen_on(&self, port: u16) -> Option<SocketAddr> {
        assert_eq!(port, PORT);
        if self.listens.fetch_add(1, SeqCst) < self.without_address {
            return None;
        }
        let free = self
            .port_address
            .unwrap_or_else(|| local_listener().local_addr().unwrap());
        *self.own.as_ref()?.target.lock().unwrap() = Some(free);
        Some(free)
    }

    fn addresses_of(&self, host: &str, port: u16) -> Vec<SocketAddr> {
        assert_eq!(port, PORT);
        self.lookups.fetch_add(1, SeqCst);
        while self.lookup_is_slow.load(SeqCst) {
            thread::sleep(POLL);
        }
        if self.hosts_are_lost.load(SeqCst) {
            return Vec::new();
        }
        let known = self.hosts.iter().filter(|(name, _)| *name == host);
        known.map(|(_, address)| *address).collect()
    }

    fn accepted_host(&self, _from: IpAddr, accept: &[String]) -> Option<String> {
        assert!(!accept.is_empty());
        if self.checks.fetch_add(1, SeqCst) < self.slow_checks {
            while !self.slow_checks_end.load(SeqCst) {
                thread::sleep(POLL);
            }
        }
        accept.first().filter(|_| !self.refuses).cloned()
    }
}

pub struct Setup {
    pub name: &'static str,
    pub unknown_hosts: Vec<&'static str>,
    pub accept: &'static str,
    pub network: TestNetwork,
    pub timings: HubTimings,
    pub view: Option<Period>,
    pub reaction: Reaction,
}

pub struct Island {
    pub hub: Hub,
    pub events: Arc<Events>,
    pub network: Arc<TestNetwork>,
}

impl Setup {
    pub fn new(name: &'static str) -> Setup {
        Setup {
            name,
            unknown_hosts: Vec::new(),
            accept: "any",
            network: TestNetwork::default(),
            timings: TIMINGS,
            view: None,
            reaction: Box::new(|_, _| {}),
        }
    }

    pub fn dials(mut self, host: &'static str, address: SocketAddr) -> Setup {
        self.network.hosts.push((host, address));
        self
    }

    pub fn listens_behind(mut self, relay: &Arc<Relay>) -> Setup {
        self.network.own = Some(Arc::clone(relay));
        self
    }

    pub fn listens(self) -> Setup {
        self.listens_behind(&Relay::start())
    }

    pub fn listens_on(mut self, address: SocketAddr) -> Setup {
        self.network.port_address = Some(address);
        self.listens()
    }

    pub fn view(mut self, period: Period) -> Setup {
        self.view = Some(period);
        self
    }

    pub fn reacts(mut self, reaction: impl Fn(&Hub, &Event) + Send + Sync + 'static) -> Setup {
        self.reaction = Box::new(reaction);
        self
    }

    pub fn start(self) -> Island {
        self.start_after(|_| {})
    }

    pub fn start_after(self, before_start: impl Fn(&Hub)) -> Island {
        let hosts = self.network.hosts.iter().map(|(name, _)| name);
        let hosts = hosts.chain(&self.unknown_hosts);
        let hub = Hub::new(HubSettings {
            name: self.name.to_string(),
            icon: MachineIcon::Server,
            port: PORT,
            connect: hosts.map(|name| name.to_string()).collect(),
            accept: self
                .network
                .own
                .iter()
                .map(|_| self.accept.into())
                .collect(),
        });
        if let Some(period) = self.view {
            hub.own_view(view_of(period));
        }
        let events = Arc::new(Events {
            hub: hub.clone(),
            reaction: self.reaction,
            seen: Mutex::default(),
            joined: Mutex::default(),
            former_names: Mutex::default(),
        });
        let network = Arc::new(self.network);
        let (seen, wires) = (Arc::clone(&events), Arc::clone(&network));
        before_start(&hub);
        hub.start_on(seen, wires, self.timings);
        Island {
            hub,
            events,
            network,
        }
    }
}

impl Island {
    pub fn lookups(&self) -> usize {
        self.network.lookups.load(SeqCst)
    }

    pub fn link_of(&self, host: &str) -> LinkStatus {
        let machines = self.hub.status().machines;
        let machine = machines.into_iter().find(|machine| machine.host == host);
        machine.unwrap().link
    }

    pub fn wait_for_link(&self, host: &str, link: &LinkStatus) {
        eventually(&format!("{host} {link:?}"), || self.link_of(host) == *link);
    }

    pub fn wait_until_it_listens(&self) {
        eventually("listening", || {
            self.hub.status().listener == ListenerStatus::Listening
        });
    }

    pub fn wait_until_threads_end(&self) {
        eventually("the end of all threads", || {
            Arc::strong_count(&self.network) == 1 && Arc::strong_count(&self.events) == 1
        });
    }

    pub fn connection(&self) -> TcpStream {
        let relay = self.network.own.as_ref().unwrap();
        eventually("listening", || relay.target.lock().unwrap().is_some());
        let stream = TcpStream::connect(relay.address).unwrap();
        stream.set_read_timeout(Some(PATIENCE)).unwrap();
        stream
    }
}

pub fn peer_host() -> (TcpListener, SocketAddr) {
    let listener = local_listener();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap();
    (listener, address)
}

pub fn dialled(host: &TcpListener) -> TcpStream {
    let mut arrived = None;
    eventually("a dial", || {
        arrived = host.accept().ok();
        arrived.is_some()
    });
    let (stream, _) = arrived.unwrap();
    stream.set_nonblocking(false).unwrap();
    stream.set_read_timeout(Some(PATIENCE)).unwrap();
    stream
}

pub struct Peer {
    reader: BufReader<TcpStream>,
    pub stream: TcpStream,
}

impl Peer {
    pub fn greet(stream: TcpStream, name: &str) -> Peer {
        Peer::greet_with(stream, &format!(r#""name":"{name}""#))
    }

    pub fn greet_with(mut stream: TcpStream, fields: &str) -> Peer {
        let hello = format!("{{\"hello\":{{\"version\":3,{fields}}}}}\n");
        stream.write_all(hello.as_bytes()).unwrap();
        let mut peer = Peer {
            reader: BufReader::new(stream.try_clone().unwrap()),
            stream,
        };
        let answer = peer.read();
        assert!(matches!(answer, Some(Message::Hello(_))), "{answer:?}");
        peer
    }

    pub fn read(&mut self) -> Option<Message> {
        let mut line = String::new();
        match self.reader.read_line(&mut line) {
            Ok(0) => None,
            Ok(_) => Some(Message::from_line(&line).unwrap()),
            Err(error) => {
                use io::ErrorKind::{ConnectionAborted, ConnectionReset};
                let closed = [ConnectionAborted, ConnectionReset];
                assert!(closed.contains(&error.kind()), "{error}");
                None
            }
        }
    }

    pub fn send_view(&mut self, period: Period) {
        self.stream.write_all(view_line(period).as_bytes()).unwrap();
    }
}

pub fn failed(reason: &str) -> LinkStatus {
    LinkStatus::Failed {
        reason: reason.to_string(),
    }
}

pub fn view_line(period: Period) -> String {
    Message::View(Box::new(view_of(period))).to_line().unwrap()
}

pub fn view_of(period: Period) -> ViewSettings {
    ViewSettings {
        period,
        ..ViewSettings::default()
    }
}

pub fn left(peer: &str) -> Event {
    Event::Left(peer.to_string())
}

pub fn view(peer: &str, period: Period) -> Event {
    Event::View(peer.to_string(), period)
}

pub fn snapshot(today_usd: u32) -> IslandSnapshot {
    match state(today_usd) {
        Message::State(state) => state.into_snapshot(),
        other => panic!("not a state: {other:?}"),
    }
}

pub fn state(today_usd: u32) -> Message {
    let line = format!(
        r#"{{"state":{{"collapsed":{{"idle":{{}}}},"period":"today","today_usd":{today_usd},"week_usd":0}}}}"#
    );
    Message::from_line(&line).unwrap()
}

pub struct LogFile {
    path: std::path::PathBuf,
}

impl LogFile {
    pub fn open() -> &'static LogFile {
        static LOG: OnceLock<LogFile> = OnceLock::new();
        LOG.get_or_init(|| {
            let name = format!("magic-island-hub-{}.log", std::process::id());
            let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
            let _ = fs::remove_file(&path);
            magic_island_log::start(&path);
            LogFile { path }
        })
    }

    pub fn lines_with(&self, text: &str) -> usize {
        let log = fs::read_to_string(&self.path).unwrap();
        log.lines().filter(|line| line.contains(text)).count()
    }
}
