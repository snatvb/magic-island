use std::io::{Read, Write};
use std::net::{Ipv6Addr, SocketAddr};
use std::sync::atomic::Ordering::SeqCst;
use std::sync::{Mutex, mpsc};
use std::thread;
use std::time::Duration;

use magic_island_domain::period::Period;
use magic_island_sync::{Hub, LinkStatus, ListenerStatus};

use super::support::*;

#[test]
fn stop_waits_for_the_running_callback_and_no_other_starts() {
    let (release, released) = mpsc::channel::<()>();
    let released = Mutex::new(released);
    let (entered, entering) = mpsc::channel();
    let hold = move |_: &Hub, _: &Event| {
        entered.send(()).unwrap();
        let _ = released.lock().unwrap().recv_timeout(PATIENCE);
    };
    let island = Setup::new("mac").listens().reacts(hold).start();
    let mut peer = Peer::greet(island.connection(), "pc");
    let views = [Period::Today, Period::Days7, Period::Days30].map(view_line);
    peer.stream.write_all(views.concat().as_bytes()).unwrap();
    entering.recv_timeout(PATIENCE).unwrap();

    thread::scope(|scope| {
        let stopping = scope.spawn(|| island.hub.stop());
        assert_eq!(peer.read(), None);
        assert_stays(|| stopping.is_finished());
        assert!(!stopping.is_finished());
        release.send(()).unwrap();
        stopping.join().unwrap();
    });

    assert_eq!(island.events.all(), [view("pc", Period::Today)]);
    assert_eq!(island.link_of("any"), LinkStatus::Waiting);
    island.wait_until_threads_end();
    assert_eq!(island.events.all(), [view("pc", Period::Today)]);
}

#[test]
fn stop_cuts_links_and_greetings_and_ends_every_thread() {
    let (pc, address) = peer_host();
    let mut setup = Setup::new("mac").dials("pc-host", address).listens();
    setup.unknown_hosts = vec!["tv"];
    setup.accept = "tv";
    let island = setup.start();
    let mut accepted = Peer::greet(island.connection(), "tv");
    accepted.send_view(Period::Days7);
    island.events.wait_for(&view("tv", Period::Days7));
    assert_stays(|| island.link_of("tv"));
    let mut linked = Peer::greet(dialled(&pc), "pc");
    linked.send_view(Period::Today);
    island.events.wait_for(&view("pc", Period::Today));
    let mut greeting = island.connection();
    greeting.read_exact(&mut [0; 1]).unwrap();

    island.hub.stop();

    assert_eq!(linked.read(), None);
    assert_eq!(accepted.read(), None);
    let _ = greeting.read_to_end(&mut Vec::new());
    island.wait_until_threads_end();
    let before_the_stop = [view("tv", Period::Days7), view("pc", Period::Today)];
    assert_eq!(island.events.all(), before_the_stop);
    assert_eq!(island.link_of("pc-host"), LinkStatus::Waiting);
    assert_eq!(island.hub.status().listener, ListenerStatus::Off);
}

#[test]
fn stop_ends_long_pauses_of_the_dialler_and_the_listener() {
    let mut setup = Setup::new("mac").listens();
    setup.unknown_hosts = vec!["pc"];
    setup.network.without_address = usize::MAX;
    setup.timings.retry = [LONG; 5];
    let island = setup.start();
    island.wait_for_link("pc", &failed("no tailnet address with this name"));
    eventually("a listener without an address", || {
        matches!(island.hub.status().listener, ListenerStatus::Failed { .. })
    });

    island.hub.stop();
    island.wait_until_threads_end();
}

#[test]
fn a_dial_that_was_looking_up_its_host_opens_no_connection_after_stop() {
    let (pc, address) = peer_host();
    let setup = Setup::new("mac").dials("pc-host", address);
    setup.network.lookup_is_slow.store(true, SeqCst);
    let island = setup.start();
    eventually("a lookup", || island.lookups() == 1);

    island.hub.stop();
    island.network.lookup_is_slow.store(false, SeqCst);
    island.wait_until_threads_end();

    assert!(pc.accept().is_err());
}

#[test]
fn a_new_hub_takes_the_port_of_the_stopped_one_and_the_peer_links_again() {
    let port = local_listener().local_addr().unwrap();
    let pc = Setup::new("pc")
        .dials("mac-host", port)
        .view(Period::Days7)
        .start();
    let first = Setup::new("mac").listens_on(port).start();
    first.events.wait_for(&view("pc", Period::Days7));

    first.hub.stop();
    let mut setup = Setup::new("mac").listens_on(port).view(Period::Days30);
    setup.timings.retry = [Duration::from_secs(1); 5];
    let second = setup.start();

    second.events.wait_for(&view("pc", Period::Days7));
    pc.events.wait_for(&view("mac", Period::Days30));
    assert!(second.network.listens.load(SeqCst) <= 2);
    assert_eq!(first.events.all(), [view("pc", Period::Days7)]);
}

#[test]
fn stop_does_nothing_before_the_start_and_the_second_time() {
    let (pc, address) = peer_host();
    let setup = Setup::new("mac").dials("pc-host", address);
    let island = setup.start_after(Hub::stop);
    let mut peer = Peer::greet(dialled(&pc), "pc");
    island.hub.stop();
    assert_eq!(peer.read(), None);
    island.wait_until_threads_end();

    let status = island.hub.status();
    island.hub.stop();
    assert_eq!(island.hub.status(), status);
}

fn port_no_other_test_is_given() -> SocketAddr {
    let below_the_ports_given_out_by_systems = 20_000 + std::process::id() as u16 % 10_000;
    (Ipv6Addr::LOCALHOST, below_the_ports_given_out_by_systems).into()
}

#[test]
fn a_change_of_the_settings_never_shows_a_failed_port() {
    let port = port_no_other_test_is_given();
    let start = || {
        let mut setup = Setup::new("mac").listens_on(port);
        setup.timings.retry = [LONG; 5];
        setup.start()
    };
    let mut island = start();
    island.wait_until_it_listens();
    for _ in 0..5 {
        island.hub.stop();
        island = start();
        eventually("the port", || {
            let listener = island.hub.status().listener;
            assert!(
                !matches!(listener, ListenerStatus::Failed { .. }),
                "{listener:?}"
            );
            listener == ListenerStatus::Listening
        });
    }
}
