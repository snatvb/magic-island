use std::io::{ErrorKind, Read};

use magic_island_sync::LinkStatus;
use magic_island_ui_app::settings_window::MachinesControl;

use super::super::BridgeControl;
use super::*;

const QUIET: Duration = Duration::from_millis(300);
const POLL: Duration = Duration::from_millis(5);

fn eventually(what: &str, mut happened: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !happened() {
        assert!(Instant::now() < deadline, "never happened: {what}");
        thread::sleep(POLL);
    }
}

fn mac_and_its_network() -> (TcpListener, Arc<OnlyMac>) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let network = Arc::new(OnlyMac(Some(listener.local_addr().unwrap())));
    (listener, network)
}

fn send(mac: &mut Mac, message: &Message) {
    let line = message.to_line().unwrap();
    mac.reader.get_mut().write_all(line.as_bytes()).unwrap();
}

fn state_of(snapshot: &IslandSnapshot) -> Message {
    Message::State(Box::new(MachineState::of(snapshot)))
}

fn wait_for_end(stream: &mut impl Read) {
    match stream.read_to_end(&mut Vec::new()) {
        Ok(_) => {}
        Err(error) => assert_eq!(error.kind(), ErrorKind::ConnectionReset),
    }
}

fn is_open(stream: &mut TcpStream) -> bool {
    stream.set_read_timeout(Some(QUIET)).unwrap();
    match stream.read_to_end(&mut Vec::new()) {
        Ok(_) => false,
        Err(error) => matches!(error.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock),
    }
}

#[derive(Default)]
struct FirstLookup {
    data_events: Mutex<Option<Receiver<DataEvent>>>,
    told_before: Mutex<Option<Vec<DataEvent>>>,
}

impl Network for FirstLookup {
    fn listen_on(&self, _port: u16) -> Option<SocketAddr> {
        None
    }

    fn addresses_of(&self, _host: &str, _port: u16) -> Vec<SocketAddr> {
        if let Some(data_events) = self.data_events.lock().unwrap().take() {
            *self.told_before.lock().unwrap() = Some(data_events.try_iter().collect());
        }
        Vec::new()
    }

    fn accepted_host(&self, _from: IpAddr, _accept: &[String]) -> Option<String> {
        None
    }
}

fn off() -> SyncSettings {
    SyncSettings::default()
}

fn on() -> SyncSettings {
    named(Some("pc"))
}

fn on_with_another_machine() -> SyncSettings {
    SyncSettings {
        connect: vec!["nas".to_string()],
        ..on()
    }
}

#[test]
fn while_sync_is_off_the_own_snapshot_is_handed_over_and_nothing_runs() {
    let network = Arc::new(OnlyMac(None));
    let desk = Desk::switched_off(Arc::clone(&network));
    let references = Arc::strong_count(&network);
    desk.bridge.apply(&off());
    let own = running(1, 1.0);
    let rows = own.rows.as_ptr();
    let handed_over = Arc::new(Mutex::new(None));
    let seen = Arc::clone(&handed_over);
    desk.bridge.screen.lock().unwrap().show = Arc::new(move |snapshot| {
        *seen.lock().unwrap() = Some(snapshot);
    });

    desk.bridge.own_changed(own);
    desk.bridge.tick(true);

    let shown = handed_over.lock().unwrap().take().unwrap();
    assert_eq!(shown.rows.as_ptr(), rows);
    assert_eq!(desk.newly_sent(), []);
    assert_eq!(desk.bridge.status(), None);
    assert_eq!(Arc::strong_count(&network), references);
}

#[test]
fn a_machine_appears_beside_the_own_snapshot_that_was_shown_before_sync() {
    let desk = Desk::switched_off(Arc::new(OnlyMac(None)));
    let (own, peer) = (running(1, 1.0), running(2, 2.0));
    desk.bridge.own_changed(own.clone());
    desk.bridge.tick(true);
    desk.bridge.apply(&on());
    assert_eq!(desk.newly_shown(), std::slice::from_ref(&own));

    desk.hub_events.state("mac", peer.clone());
    assert_eq!(desk.newly_shown(), [both(&own, &peer)]);

    let changed = running(2, 3.0);
    desk.hub_events.state("mac", changed.clone());
    assert_eq!(desk.tick_at(1_000, true), [both(&own, &changed)]);
}

#[test]
fn other_machines_leave_the_island_when_sync_is_changed_or_switched_off() {
    for (next, wanted) in [(off(), false), (on_with_another_machine(), true)] {
        let own = running(1, 1.0);
        let desk = Desk::with_own_and_peer(&own, &running(2, 2.0));

        desk.bridge.apply(&next);

        assert_eq!(desk.newly_shown(), [own]);
        assert_eq!(desk.newly_sent(), [DataEvent::PeersWanted(wanted)]);
        let newer = running(1, 5.0);
        desk.bridge.own_changed(newer.clone());
        assert_eq!(desk.newly_shown(), [newer]);
        let status = desk.bridge.status();
        let hosts = status.map(|status| status.machines[0].host.clone());
        assert_eq!(hosts.as_ref(), next.connect.first());
    }
}

#[test]
fn the_settings_window_switches_sync_and_reads_its_state_through_the_control() {
    let desk = Desk::switched_off(Arc::new(OnlyMac(None)));
    let control = BridgeControl(Arc::clone(&desk.bridge));
    assert_eq!(control.status(), None);

    MachinesControl::apply(&control, &on());

    let hosts = control.status().map(|status| status.machines.len());
    assert_eq!(hosts, Some(1));
    assert_eq!(desk.newly_sent(), [DataEvent::PeersWanted(true)]);
}

#[test]
fn equal_settings_keep_the_link() {
    let (listener, network) = mac_and_its_network();
    let desk = Desk::switched_off(network);
    desk.bridge.apply(&on());
    let mut mac = Mac::dialled(listener);
    assert_eq!(mac.read(), hello("pc"));
    let connected = || {
        let status = desk.bridge.status().unwrap();
        matches!(status.machines[0].link, LinkStatus::Connected { .. })
    };
    eventually("a link", connected);
    assert_eq!(desk.newly_sent(), [DataEvent::PeersWanted(true)]);

    desk.bridge.apply(&SyncSettings {
        port: Some(on().port()),
        ..on()
    });

    assert!(connected());
    assert_eq!(desk.newly_sent(), []);
    let snapshot = running(2, 7.5);
    desk.bridge.peer_output().state("mac", &snapshot);
    assert_eq!(mac.read(), state_of(&snapshot));
}

#[test]
fn the_engine_hears_of_a_machine_only_between_on_and_off() {
    let (listener, network) = mac_and_its_network();
    let desk = Desk::switched_off(network);
    desk.bridge.apply(&on());
    let mut mac = Mac::dialled(listener);
    send(&mut mac, &Message::View(Box::default()));
    let told = [(); 2].map(|()| desk.data_events.recv_timeout(PATIENCE).unwrap());

    desk.bridge.apply(&off());

    let joined = DataEvent::PeerView {
        peer: "mac".to_string(),
        view: Some(Box::default()),
    };
    assert_eq!(told, [DataEvent::PeersWanted(true), joined]);
    wait_for_end(&mut mac.reader);
    thread::sleep(QUIET);
    assert_eq!(desk.newly_sent(), [DataEvent::PeersWanted(false)]);
}

#[test]
fn apply_leaves_the_screen_to_a_running_callback_of_the_old_hub() {
    let (listener, network) = mac_and_its_network();
    let desk = Desk::switched_off(network);
    let own = running(1, 1.0);
    desk.bridge.own_changed(own.clone());
    desk.bridge.apply(&on());
    let mut mac = Mac::dialled(listener);
    let screen = desk.bridge.screen.lock().unwrap();
    send(&mut mac, &state_of(&running(2, 2.0)));

    thread::scope(|scope| {
        let applying = scope.spawn(|| desk.bridge.apply(&off()));
        wait_for_end(&mut mac.reader);
        drop(screen);
        applying.join().unwrap();
    });

    assert_eq!(desk.newly_shown().last(), Some(&own));
    assert_eq!(desk.bridge.status(), None);
}

#[test]
fn the_last_of_quick_changes_wins_and_leaves_one_link() {
    let (listener, network) = mac_and_its_network();
    let desk = Desk::switched_off(Arc::clone(&network));
    let references_while_off = Arc::strong_count(&network);
    for settings in [on(), off(), on(), off(), on()] {
        desk.bridge.apply(&settings);
    }

    listener.set_nonblocking(true).unwrap();
    let mut streams = Vec::new();
    eventually("a link", || {
        if let Ok((mut stream, _)) = listener.accept() {
            stream.set_nonblocking(false).unwrap();
            let _ = stream.write_all(hello("mac").to_line().unwrap().as_bytes());
            streams.push(stream);
        }
        let status = desk.bridge.status().unwrap();
        matches!(status.machines[0].link, LinkStatus::Connected { .. })
    });

    let open = streams
        .iter_mut()
        .filter_map(|stream| is_open(stream).then_some(()));
    assert_eq!(open.count(), 1);
    assert!(listener.accept().is_err());
    eventually("one hub", || {
        Arc::strong_count(&network) == references_while_off + 1
    });
    let wanted = [true, false, true, false, true].map(DataEvent::PeersWanted);
    assert_eq!(desk.newly_sent(), wanted);
}

#[test]
fn the_engine_is_told_before_the_first_machine_is_looked_up() {
    let network = Arc::new(FirstLookup::default());
    let desk = Desk::switched_off(Arc::clone(&network));
    *network.data_events.lock().unwrap() = Some(desk.data_events);
    let enough_to_meet_a_late_message = (0..100).map(|number| format!("pc-{number}"));

    desk.bridge.apply(&SyncSettings {
        connect: enough_to_meet_a_late_message.collect(),
        ..on()
    });

    let told_before = || network.told_before.lock().unwrap().clone();
    eventually("a lookup", || told_before().is_some());
    assert_eq!(told_before(), Some(vec![DataEvent::PeersWanted(true)]));
    desk.bridge.apply(&off());
}
