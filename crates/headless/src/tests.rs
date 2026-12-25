use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use magic_island_domain::period::Period;
use magic_island_island::IslandSnapshot;
use magic_island_island::usage::UsageParts;
use magic_island_protocol::ViewSettings;
use magic_island_settings::MachineIcon;
use magic_island_store::cli::{Options, parse};
use magic_island_sync::{
    Hello, HubTimings, Link, LinkEnd, LinkTimings, MachineState, Meeting, Message, Network, Outbox,
    Received, UsagePeriod,
};

mod events;
mod links;
mod starting;
mod wishes;

const PATIENCE: Duration = Duration::from_secs(20);
const LONG: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(5);
const PORT: u16 = 4711;
const NOW: &str = "2026-12-02T12:00:00Z";
const TODAY_TITLE: &str = "Secret plan of today";
const EARLIER_TITLE: &str = "Secret plan of last week";

const LINK_TIMINGS: LinkTimings = LinkTimings {
    greeting: LONG,
    ping: LONG,
    silence: LONG,
};

const TIMINGS: HubTimings = HubTimings {
    link: LINK_TIMINGS,
    connect: PATIENCE,
    retry: [Duration::from_millis(20); 5],
    refused: Duration::from_millis(20),
    steady: LONG,
};

fn wait_for<T>(what: &str, mut found: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + PATIENCE;
    loop {
        if let Some(found) = found() {
            return found;
        }
        assert!(Instant::now() < deadline, "never happened: {what}");
        thread::sleep(POLL);
    }
}

struct Folder {
    path: PathBuf,
}

impl Folder {
    fn new() -> Folder {
        static CREATED: AtomicUsize = AtomicUsize::new(0);
        let serial = CREATED.fetch_add(1, SeqCst);
        let name = format!("magic-island-headless-{}-{serial}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(path.join("logs/project")).unwrap();
        Folder { path }
    }

    fn with_two_sessions() -> Folder {
        let folder = Folder::new();
        for (day, title) in [("02", TODAY_TITLE), ("29", EARLIER_TITLE)] {
            let month = if day == "29" { "11" } else { "12" };
            let at = format!("2026-{month}-{day}T11");
            let session = [
                format!(r#"{{"type":"custom-title","customTitle":"{title}"}}"#),
                format!(
                    r#"{{"type":"user","timestamp":"{at}:00:00.000Z","message":{{"content":"Secret prompt"}}}}"#
                ),
                format!(
                    r#"{{"type":"assistant","timestamp":"{at}:01:00.000Z","requestId":"req_{day}","message":{{"id":"msg_{day}","model":"claude-opus-5-5","stop_reason":"end_turn","usage":{{"input_tokens":1000000,"output_tokens":0}}}}}}"#
                ),
            ];
            let file = format!("logs/project/session-{day}.jsonl");
            fs::write(folder.path.join(file), session.join("\n") + "\n").unwrap();
        }
        folder
    }

    fn settings_file(&self) -> PathBuf {
        self.path.join("settings.toml")
    }

    fn options(&self, sync: &str, flags: &[&str]) -> Options {
        fs::write(self.settings_file(), sync).unwrap();
        let text = |path: &Path| path.to_str().unwrap().to_string();
        let mut arguments = vec![
            "--settings".to_string(),
            text(&self.settings_file()),
            "--logs-dir".to_string(),
            text(&self.path.join("logs")),
            "--now".to_string(),
            NOW.to_string(),
        ];
        arguments.extend(flags.iter().map(|flag| flag.to_string()));
        parse(arguments).unwrap()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn log_text() -> String {
    static LOG: OnceLock<PathBuf> = OnceLock::new();
    let path = LOG.get_or_init(|| {
        let program = std::env::current_exe().unwrap();
        let path = program.with_extension(format!("{}.log", std::process::id()));
        magic_island_log::start(&path);
        path
    });
    fs::read_to_string(path).unwrap()
}

fn local_listener() -> TcpListener {
    const FIRST_PORT_NO_SYSTEM_GIVES_OUT: usize = 20_000;
    const PORTS: usize = 10_000;
    const PORTS_PER_PROCESS: usize = 100;
    static TRIED: AtomicUsize = AtomicUsize::new(0);
    static OWNED_UNTIL_THE_PROCESS_ENDS: Mutex<Vec<UdpSocket>> = Mutex::new(Vec::new());
    let first = std::process::id() as usize * PORTS_PER_PROCESS;
    (0..PORTS)
        .find_map(|_| {
            let index = (first + TRIED.fetch_add(1, SeqCst)) % PORTS;
            let address = (
                Ipv4Addr::LOCALHOST,
                (FIRST_PORT_NO_SYSTEM_GIVES_OUT + index) as u16,
            );
            let owner = UdpSocket::bind(address).ok()?;
            let listener = TcpListener::bind(address).ok()?;
            OWNED_UNTIL_THE_PROCESS_ENDS.lock().unwrap().push(owner);
            Some(listener)
        })
        .expect("a port no other test owns")
}

struct LocalNetwork {
    own: SocketAddr,
    dialled: TcpListener,
    tailscale_runs: AtomicBool,
    before_it_listens: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    questions: AtomicUsize,
}

impl LocalNetwork {
    fn new() -> Arc<LocalNetwork> {
        let dialled = local_listener();
        dialled.set_nonblocking(true).unwrap();
        Arc::new(LocalNetwork {
            own: local_listener().local_addr().unwrap(),
            dialled,
            tailscale_runs: AtomicBool::new(true),
            before_it_listens: Mutex::default(),
            questions: AtomicUsize::new(0),
        })
    }

    fn runs(&self) -> bool {
        self.questions.fetch_add(1, SeqCst);
        self.tailscale_runs.load(SeqCst)
    }

    fn stream_from_the_island(&self) -> TcpStream {
        let stream = wait_for("a dial", || self.dialled.accept().ok()).0;
        stream.set_nonblocking(false).unwrap();
        stream
    }

    fn stream_to_the_island(&self) -> TcpStream {
        wait_for("the port", || TcpStream::connect(self.own).ok())
    }
}

impl Network for LocalNetwork {
    fn listen_on(&self, port: u16) -> Option<SocketAddr> {
        assert_eq!(port, PORT);
        if let Some(react) = self.before_it_listens.lock().unwrap().take() {
            react();
        }
        self.runs().then_some(self.own)
    }

    fn addresses_of(&self, host: &str, port: u16) -> Vec<SocketAddr> {
        assert_eq!((host, port), ("dialled", PORT));
        let address = self.runs().then(|| self.dialled.local_addr().unwrap());
        address.into_iter().collect()
    }

    fn accepted_host(&self, _from: IpAddr, accept: &[String]) -> Option<String> {
        accept.first().cloned()
    }
}

fn greeted(stream: TcpStream, name: &str) -> Result<Link, LinkEnd> {
    let own = Hello::new(name, MachineIcon::Laptop);
    Meeting::greet(stream, own, LINK_TIMINGS)?.into_link()
}

struct Machine {
    name_of_the_island: String,
    icon_of_the_island: MachineIcon,
    outbox: Arc<Outbox>,
    received: Receiver<Received>,
}

impl Machine {
    fn greet(stream: TcpStream, name: &str) -> Machine {
        Machine::over(greeted(stream, name).unwrap())
    }

    fn over(link: Link) -> Machine {
        let name_of_the_island = link.peer().to_string();
        let icon_of_the_island = link.peer_icon();
        let outbox = Arc::<Outbox>::default();
        let (arrived, received) = mpsc::channel();
        let talking = Arc::clone(&outbox);
        thread::spawn(move || {
            link.talk(&talking, |message| {
                let _ = arrived.send(message);
            });
        });
        Machine {
            name_of_the_island,
            icon_of_the_island,
            outbox,
            received,
        }
    }

    fn views(self, period: Period) -> Machine {
        self.outbox.view(&ViewSettings {
            period,
            ..ViewSettings::default()
        });
        self
    }

    fn next(&self) -> Received {
        self.received.recv_timeout(PATIENCE).expect("a message")
    }

    fn wait_for<T>(&self, wanted: impl Fn(Received) -> Option<T>) -> T {
        loop {
            if let Some(found) = wanted(self.next()) {
                return found;
            }
        }
    }

    fn state(&self) -> IslandSnapshot {
        self.wait_for(|message| match message {
            Received::State(state) => Some(state.into_snapshot()),
            _ => None,
        })
    }
}

fn titles(snapshot: &IslandSnapshot) -> Vec<&str> {
    snapshot.rows.iter().map(|row| row.name.as_str()).collect()
}

fn foreign_state() -> MachineState {
    let line = r#"{"state":{"collapsed":{"idle":{}},"period":"today","today_usd":1,"week_usd":1}}"#;
    match Message::from_line(line).unwrap() {
        Message::State(state) => *state,
        other => panic!("not a state: {other:?}"),
    }
}

fn foreign_usage() -> UsageParts {
    UsageParts {
        period: UsagePeriod::Days7,
        complete: true,
        points: Vec::new(),
        models: Vec::new(),
        cache_savings_usd: 0.0,
    }
}
