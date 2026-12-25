use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Barrier, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, TimeZone, Utc};

use magic_island_domain::period::Period;
use magic_island_domain::session::Provider;
use magic_island_island::{Collapsed, IslandSnapshot, LimitRings, SessionRow};
use magic_island_protocol::{DataEvent, SpeedWindowSwitches, ViewSettings};
use magic_island_settings::{MachineIcon, SyncSettings};
use magic_island_sync::{
    Counted, Hello, HubSettings, HubTimings, LinkTimings, Machine, MachineState, Message, Network,
    PROTOCOL_VERSION, PeerEvents, merged, own_version,
};

use super::{HubEvents, Latest, Screen, Show, SyncBridge, hub_settings};

mod apply;
mod counting;
mod icon;
mod limits;
mod sharing;
mod updates;
mod usage;

const ROUNDS: u32 = 500;
const SLOW_SHOW_YIELDS: usize = 5_000;
const PATIENCE: Duration = Duration::from_secs(10);
const TIMINGS: HubTimings = HubTimings {
    link: LinkTimings {
        greeting: PATIENCE,
        ping: Duration::from_secs(60),
        silence: Duration::from_secs(60),
    },
    connect: PATIENCE,
    retry: [Duration::from_millis(20); 5],
    refused: Duration::from_millis(20),
    steady: PATIENCE,
};

struct Desk {
    bridge: Arc<SyncBridge>,
    hub_events: HubEvents,
    shown: Receiver<IslandSnapshot>,
    next_show_is_slow: Arc<AtomicBool>,
    data_events: Receiver<DataEvent>,
    millis: Arc<AtomicU64>,
    local_time: Arc<Mutex<DateTime<Utc>>>,
    switches: SpeedWindowSwitches,
}

impl Desk {
    fn new() -> Desk {
        let desk = Desk::switched_off(Arc::new(OnlyMac(None)));
        desk.bridge.apply(&named(Some("pc")));
        assert_eq!(desk.newly_sent(), [DataEvent::PeersWanted(true)]);
        desk
    }

    fn switched_off(network: Arc<impl Network>) -> Desk {
        let (screen, shown) = mpsc::channel();
        let next_show_is_slow = Arc::<AtomicBool>::default();
        let slow = Arc::clone(&next_show_is_slow);
        let latest = Latest::default();
        let shown_last = Arc::clone(&latest);
        let show: Show = Arc::new(move |snapshot| {
            if slow.swap(false, Ordering::Relaxed) {
                for _ in 0..SLOW_SHOW_YIELDS {
                    thread::yield_now();
                }
            }
            *shown_last.lock().unwrap() = Some(snapshot.clone());
            let _ = screen.send(snapshot);
        });
        let millis = Arc::<AtomicU64>::default();
        let local_time = Arc::new(Mutex::new(local(22, 12, 0)));
        let switches = SpeedWindowSwitches::default();
        let (start, passed, now) = (Instant::now(), millis.clone(), local_time.clone());
        let screen = Screen {
            viewer: None,
            latest,
            panel_open: false,
            switches: switches.clone(),
            clock: Box::new(move || *now.lock().unwrap()),
            stopwatch: Box::new(move || {
                start + Duration::from_millis(passed.load(Ordering::Relaxed))
            }),
            show,
        };
        let bridge = SyncBridge::on_network(screen, network, TIMINGS);
        let (sender, data_events) = mpsc::channel();
        bridge.connect_engine(sender);
        Desk {
            hub_events: HubEvents(Arc::clone(&bridge)),
            bridge,
            shown,
            next_show_is_slow,
            data_events,
            millis,
            local_time,
            switches,
        }
    }

    fn with_own_and_peer(own: &IslandSnapshot, peer: &IslandSnapshot) -> Desk {
        let desk = Desk::new();
        desk.bridge.own_changed(own.clone());
        desk.hub_events.state("mac", peer.clone());
        assert_eq!(desk.newly_shown(), [own.clone(), both(own, peer)]);
        desk
    }

    fn tick_at(&self, millis: u64, panel_open: bool) -> Vec<IslandSnapshot> {
        self.millis.store(millis, Ordering::Relaxed);
        self.bridge.tick(panel_open);
        self.newly_shown()
    }

    fn newly_shown(&self) -> Vec<IslandSnapshot> {
        self.shown.try_iter().collect()
    }

    fn newly_sent(&self) -> Vec<DataEvent> {
        self.data_events.try_iter().collect()
    }
}

struct OnlyMac(Option<SocketAddr>);

impl Network for OnlyMac {
    fn listen_on(&self, _port: u16) -> Option<SocketAddr> {
        None
    }

    fn addresses_of(&self, host: &str, _port: u16) -> Vec<SocketAddr> {
        let mac = self.0.filter(|_| host == "mac");
        mac.into_iter().collect()
    }

    fn accepted_host(&self, _from: IpAddr, _accept: &[String]) -> Option<String> {
        None
    }
}

struct Mac {
    reader: BufReader<TcpStream>,
}

impl Mac {
    fn dialled(listener: TcpListener) -> Mac {
        let (sender, dialled) = mpsc::channel();
        thread::spawn(move || sender.send(listener.accept()));
        let (mut stream, _) = dialled.recv_timeout(PATIENCE).unwrap().unwrap();
        stream.set_read_timeout(Some(PATIENCE)).unwrap();
        stream
            .write_all(hello("mac").to_line().unwrap().as_bytes())
            .unwrap();
        Mac {
            reader: BufReader::new(stream),
        }
    }

    fn read(&mut self) -> Message {
        let mut line = String::new();
        self.reader.read_line(&mut line).unwrap();
        Message::from_line(&line).unwrap()
    }
}

fn hello(name: &str) -> Message {
    Message::Hello(Hello {
        version: PROTOCOL_VERSION,
        name: name.to_string(),
        icon: usual_icon(),
        takes_icon: true,
        takes_name: true,
        app: Some(own_version()),
        ..Hello::default()
    })
}

fn usual_icon() -> MachineIcon {
    SyncSettings::default().shown_icon()
}

fn local(day: u32, hour: u32, minute: u32) -> DateTime<Utc> {
    Local
        .with_ymd_and_hms(2026, 12, day, hour, minute, 0)
        .unwrap()
        .to_utc()
}

fn named(name: Option<&str>) -> SyncSettings {
    SyncSettings {
        name: name.map(str::to_string),
        connect: vec!["mac".to_string()],
        ..SyncSettings::default()
    }
}

fn running(count: usize, today_usd: f64) -> IslandSnapshot {
    let mut row = SessionRow::new(Provider::Claude, "session");
    row.running_since = Some(local(22, 11, 0));
    IslandSnapshot {
        collapsed: Collapsed::Running {
            providers: vec![Provider::Claude],
            total_usd: today_usd,
            count,
        },
        live_tokens_per_second: None,
        combined: None,
        period: Period::Today,
        rows: vec![row],
        machines: Vec::new(),
        limit_groups: Vec::new(),
        own_machine: None,
        other_limits: Vec::new(),
        rings: LimitRings::default(),
        today_usd,
        week_usd: 0.0,
        month_usd: None,
        today_models: Vec::new(),
        today_agents: Vec::new(),
        week_models: Vec::new(),
        week_agents: Vec::new(),
        month_models: Vec::new(),
        month_agents: Vec::new(),
        unpriced_models: BTreeSet::new(),
        models_seen: BTreeSet::new(),
        reported_models: BTreeSet::new(),
    }
}

fn both(own: &IslandSnapshot, peer: &IslandSnapshot) -> IslandSnapshot {
    let machine = |name, icon, snapshot| Machine {
        name,
        icon,
        snapshot,
        gone_at: None,
    };
    merged(
        machine("pc", usual_icon(), own),
        [machine("mac", MachineIcon::Desktop, peer)],
        Counted::default(),
    )
}

#[test]
fn sync_needs_a_machine_in_a_list_and_a_machine_name() {
    let only_accepts = SyncSettings {
        connect: Vec::new(),
        accept: vec!["mac".to_string()],
        ..named(Some("pc"))
    };
    let no_machines = SyncSettings {
        connect: Vec::new(),
        ..named(Some("pc"))
    };
    let switched_off = SyncSettings {
        enabled: false,
        ..named(Some("pc"))
    };
    for (sync, created) in [
        (SyncSettings::default(), false),
        (no_machines, false),
        (named(None), false),
        (named(Some("a/b")), false),
        (named(Some("pc")), true),
        (only_accepts, true),
        (switched_off, false),
    ] {
        let desk = Desk::switched_off(Arc::new(OnlyMac(None)));
        desk.bridge.apply(&sync);
        assert_eq!(desk.bridge.status().is_some(), created, "{sync:?}");
        assert_eq!(desk.newly_sent().len(), usize::from(created), "{sync:?}");
    }
}

#[test]
fn without_a_peer_the_own_snapshot_is_shown_unchanged() {
    let desk = Desk::new();
    let own = running(1, 1.0);
    desk.bridge.own_changed(own.clone());
    assert_eq!(desk.newly_shown(), [own]);
}

#[test]
fn the_first_state_of_a_peer_is_shown_at_once() {
    let desk = Desk::with_own_and_peer(&running(1, 1.0), &running(2, 2.0));
    assert_eq!(desk.newly_sent(), []);
}

#[test]
fn a_dollar_change_of_a_peer_is_shown_once_after_five_seconds() {
    let own = running(1, 1.0);
    let desk = Desk::with_own_and_peer(&own, &running(1, 2.0));
    let changed = running(1, 3.0);
    desk.hub_events.state("mac", changed.clone());
    assert_eq!(desk.newly_shown(), []);
    assert_eq!(desk.tick_at(1_000, false), []);
    assert_eq!(desk.tick_at(4_000, false), []);
    assert_eq!(desk.tick_at(5_000, false), [both(&own, &changed)]);
    assert_eq!(desk.tick_at(10_000, false), []);
}

#[test]
fn an_open_panel_shows_a_dollar_change_a_second_after_the_last_draw() {
    let own = running(1, 1.0);
    let desk = Desk::with_own_and_peer(&own, &running(1, 2.0));
    for (usd, too_early, due) in [(3.0, None, 1_000), (4.0, Some(1_999), 2_000)] {
        let changed = running(1, usd);
        desk.hub_events.state("mac", changed.clone());
        if let Some(millis) = too_early {
            assert_eq!(desk.tick_at(millis, true), []);
        }
        assert_eq!(desk.tick_at(due, true), [both(&own, &changed)]);
    }

    let changed = running(1, 5.0);
    desk.hub_events.state("mac", changed.clone());
    assert_eq!(desk.tick_at(3_000, false), []);
    assert_eq!(desk.tick_at(7_000, false), [both(&own, &changed)]);
}

#[test]
fn the_view_of_a_peer_goes_to_the_data_thread() {
    let desk = Desk::new();
    let view = ViewSettings {
        period: Period::Days30,
        ..ViewSettings::default()
    };
    desk.hub_events.view("mac", view.clone());
    let expected = DataEvent::PeerView {
        peer: "mac".to_string(),
        view: Some(Box::new(view)),
    };
    assert_eq!(desk.newly_sent(), [expected]);
}

#[test]
fn a_peer_that_left_is_not_watched_and_its_rows_no_longer_run() {
    let desk = Desk::with_own_and_peer(&running(1, 1.0), &running(1, 2.0));
    desk.hub_events.left("mac");
    let expected = DataEvent::PeerView {
        peer: "mac".to_string(),
        view: None,
    };
    assert_eq!(desk.newly_sent(), [expected]);

    let shown = desk.newly_shown();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].today_usd, 3.0);
    let running_rows: Vec<&str> = shown[0]
        .rows
        .iter()
        .filter(|row| row.running_since.is_some())
        .map(|row| row.id.as_str())
        .collect();
    assert_eq!(running_rows, ["session"]);
    assert_eq!(shown[0].rows.len(), 2);
}

#[test]
fn a_peer_that_left_is_forgotten_at_local_midnight() {
    let own = running(1, 1.0);
    let desk = Desk::with_own_and_peer(&own, &running(1, 2.0));
    *desk.local_time.lock().unwrap() = local(22, 0, 0);
    desk.hub_events.left("mac");
    assert_eq!(desk.newly_shown().len(), 1);
    *desk.local_time.lock().unwrap() = local(22, 23, 59);
    assert_eq!(desk.tick_at(1_000, false), []);
    *desk.local_time.lock().unwrap() = local(23, 0, 0);
    assert_eq!(desk.tick_at(2_000, false), [own]);
}

#[test]
fn a_state_for_a_machine_that_is_not_connected_goes_nowhere() {
    let desk = Desk::new();
    let mut output = desk.bridge.peer_output();
    output.own_view(ViewSettings::default());
    output.state("mac", &running(1, 1.0));
    assert_eq!(desk.newly_shown(), []);
    assert_eq!(desk.newly_sent(), []);
}

#[test]
fn the_last_shown_snapshot_holds_the_newest_numbers_of_both_threads() {
    let desk = Desk::new();
    let (bridge, hub_events) = (&desk.bridge, &desk.hub_events);
    for round in 1..=ROUNDS {
        let own = running(1, f64::from(round));
        let peer = running(1 + round as usize % 2, f64::from(round) / 4.0);
        desk.next_show_is_slow.store(true, Ordering::Relaxed);
        let together = Barrier::new(2);
        thread::scope(|scope| {
            scope.spawn(|| {
                together.wait();
                bridge.own_changed(own.clone());
            });
            scope.spawn(|| {
                together.wait();
                hub_events.state("mac", peer.clone());
            });
        });
        let last = desk.newly_shown().pop();
        assert_eq!(last, Some(both(&own, &peer)), "round {round}");
    }
}

#[test]
fn the_hub_gets_the_name_the_port_and_both_lists_of_the_settings() {
    for (port, expected_port, takes_update) in [(Some(5_000), 5_000, false), (None, 47_615, true)] {
        let sync = SyncSettings {
            enabled: true,
            name: Some("pc".to_string()),
            icon: Some(MachineIcon::Cloud),
            port,
            connect: vec!["mac".to_string(), "laptop".to_string()],
            accept: vec!["server".to_string()],
            ..SyncSettings::default()
        };
        let expected = HubSettings {
            name: "pc".to_string(),
            icon: MachineIcon::Cloud,
            port: expected_port,
            connect: vec!["mac".to_string(), "laptop".to_string()],
            accept: vec!["server".to_string()],
            version: own_version(),
            takes_update,
        };
        assert_eq!(hub_settings(&sync, takes_update), Some(expected));
    }
}

#[test]
fn the_own_view_and_a_state_reach_a_connected_machine() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let desk = Desk::switched_off(Arc::new(OnlyMac(Some(address))));
    desk.bridge.apply(&named(Some("pc")));
    let mut output = desk.bridge.peer_output();
    let view = ViewSettings {
        period: Period::Days30,
        ..ViewSettings::default()
    };
    output.own_view(view.clone());

    let mut mac = Mac::dialled(listener);
    assert_eq!(mac.read(), hello("pc"));
    assert_eq!(mac.read(), Message::View(Box::new(view)));

    let snapshot = running(2, 7.5);
    output.state("mac", &snapshot);
    let expected = Message::State(Box::new(MachineState::of(&snapshot)));
    assert_eq!(mac.read(), expected);
}
