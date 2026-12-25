use std::io::{Read, Write};
use std::net::Ipv6Addr;
use std::sync::atomic::Ordering::SeqCst;
use std::time::{Duration, Instant};

use magic_island_domain::period::Period;
use magic_island_sync::{LinkStatus, ListenerStatus, PROTOCOL_VERSION};

use super::support::*;

const NO_ADDRESS: &str = "not found in Tailscale; add it by its name there";
const HOST_NO_OTHER_TEST_LOGS: Ipv6Addr = Ipv6Addr::LOCALHOST;
const VISIBLE_PAUSE: Duration = Duration::from_millis(500);

fn connected(name: &str) -> LinkStatus {
    LinkStatus::Connected {
        name: name.to_string(),
        icon: Default::default(),
        takes_icon: false,
        takes_name: false,
        renaming_to: None,
        last_change: None,
    }
}

#[test]
fn a_machine_that_dials_us_is_connected_and_not_dialled_until_it_leaves() {
    let mut setup = Setup::new("mac").listens();
    setup.unknown_hosts = vec!["pc"];
    setup.accept = "PC";
    let island = setup.start();
    island.wait_for_link("pc", &failed(NO_ADDRESS));

    let mut peer = Peer::greet(island.connection(), "Office");
    peer.send_view(Period::Today);
    island.events.wait_for(&view("Office", Period::Today));
    assert_eq!(island.link_of("pc"), connected("Office"));
    assert_eq!(island.hub.status().machines.len(), 1);
    assert_stays(|| island.lookups());

    let before = island.lookups();
    drop(peer);
    eventually("a dial after the link", || island.lookups() > before);
}

#[test]
fn the_last_change_is_the_moment_of_the_last_state() {
    let (pc, address) = peer_host();
    let island = Setup::new("mac").dials("pc-host", address).start();
    let mut peer = Peer::greet(dialled(&pc), "pc");
    island.wait_for_link("pc-host", &connected("pc"));

    let mut previous = Instant::now();
    for today_usd in [1, 2] {
        let line = state(today_usd).to_line().unwrap();
        peer.stream.write_all(line.as_bytes()).unwrap();
        let arrived = Event::State("pc".into(), f64::from(today_usd));
        island.events.wait_for(&arrived);
        let LinkStatus::Connected {
            last_change: Some(last_change),
            ..
        } = island.link_of("pc-host")
        else {
            panic!("no last change: {:?}", island.hub.status());
        };
        assert!(previous < last_change && last_change <= Instant::now());
        previous = last_change;
    }

    peer.send_view(Period::Today);
    island.events.wait_for(&view("pc", Period::Today));
    let unchanged = LinkStatus::Connected {
        name: "pc".to_string(),
        icon: Default::default(),
        takes_icon: false,
        takes_name: false,
        renaming_to: None,
        last_change: Some(previous),
    };
    assert_eq!(island.link_of("pc-host"), unchanged);
}

#[test]
fn a_machine_whose_link_ended_waits_until_the_next_dial_fails() {
    let (pc, address) = peer_host();
    let mut setup = Setup::new("mac").dials("pc-host", address);
    setup.timings.retry = [VISIBLE_PAUSE; 5];
    let island = setup.start();
    let peer = Peer::greet(dialled(&pc), "pc");
    island.wait_for_link("pc-host", &connected("pc"));

    island.network.hosts_are_lost.store(true, SeqCst);
    drop(peer);
    island.wait_for_link("pc-host", &LinkStatus::Waiting);
    island.wait_for_link("pc-host", &failed(NO_ADDRESS));
}

#[test]
fn a_dial_that_fails_during_a_link_is_forgotten_when_the_link_ends() {
    let mut setup = Setup::new("mac").listens();
    setup.unknown_hosts = vec!["pc"];
    setup.accept = "pc";
    setup.timings.retry = [LONG; 5];
    setup.network.lookup_is_slow.store(true, SeqCst);
    let island = setup.start();
    eventually("a lookup", || island.lookups() == 1);
    let peer = Peer::greet(island.connection(), "pc");
    island.wait_for_link("pc", &connected("pc"));

    island.network.lookup_is_slow.store(false, SeqCst);
    assert_stays(|| island.link_of("pc"));
    drop(peer);

    island.wait_for_link("pc", &LinkStatus::Waiting);
}

#[test]
fn a_machine_that_does_not_fit_fails_on_both_sides_until_it_links() {
    for (version, name, reason) in [
        (PROTOCOL_VERSION, "Mac", "both machines have the same name"),
        (
            77,
            "pc",
            "the other machine has a newer Magic Island, update this one",
        ),
        (
            1,
            "pc",
            "the other machine has an older Magic Island, update it",
        ),
    ] {
        let (host, address) = peer_host();
        let port = listener_on(HOST_NO_OTHER_TEST_LOGS);
        let mut setup = Setup::new("mac")
            .dials("host", address)
            .listens_on(port.local_addr().unwrap());
        drop(port);
        setup.accept = "guest";
        setup.timings.refused = LONG;
        let island = setup.start();
        island.wait_until_it_listens();
        for mut stream in [dialled(&host), island.connection()] {
            let hello = format!("{{\"hello\":{{\"version\":{version},\"name\":\"{name}\"}}}}\n");
            stream.write_all(hello.as_bytes()).unwrap();
            let _ = stream.read_to_end(&mut Vec::new());
        }
        island.wait_for_link("host", &failed(reason));
        island.wait_for_link("guest", &failed(reason));

        let guest = Peer::greet(island.connection(), "renamed");
        island.wait_for_link("guest", &connected("renamed"));
        drop(guest);
        island.wait_for_link("guest", &LinkStatus::Waiting);
        assert_eq!(island.link_of("host"), failed(reason));
    }
}

#[test]
fn the_listener_fails_while_the_port_is_taken_and_listens_soon_after() {
    let occupant = local_listener();
    let mut setup = Setup::new("mac").listens_on(occupant.local_addr().unwrap());
    setup.timings.refused = LONG;
    let island = setup.start();
    eventually("a failure", || {
        matches!(
            island.hub.status().listener,
            ListenerStatus::Failed { reason } if reason.starts_with("address in use")
        )
    });
    drop(occupant);
    island.wait_until_it_listens();
}

#[test]
fn of_two_machines_with_one_name_only_the_linked_one_is_connected_and_dialled() {
    let (home, home_address) = peer_host();
    let work = listener_on(HOST_NO_OTHER_TEST_LOGS);
    work.set_nonblocking(true).unwrap();
    let island = Setup::new("mac")
        .dials("home", home_address)
        .dials("work", work.local_addr().unwrap())
        .start();
    let shares_its_name = failed("two machines are called pc, rename one");
    let mut at_home = Peer::greet(dialled(&home), "pc");
    island.wait_for_link("home", &connected("pc"));

    let at_work = Peer::greet(dialled(&work), "PC");
    assert_eq!(at_home.read(), None);
    island.wait_for_link("work", &connected("pc"));
    assert_eq!(island.link_of("home"), shares_its_name);
    assert_stays(|| (island.lookups(), island.hub.status()));

    drop((work, at_work));
    let _at_home = Peer::greet(dialled(&home), "pc");
    island.wait_for_link("home", &connected("pc"));
    assert_eq!(island.link_of("work"), shares_its_name);
}

#[test]
fn a_machine_stays_connected_when_its_second_island_leaves() {
    let island = Setup::new("mac").listens().start();
    let _first = Peer::greet(island.connection(), "pc");
    island.wait_for_link("any", &connected("pc"));
    let second = Peer::greet(island.connection(), "pc-dev");
    island.wait_for_link("any", &connected("pc-dev"));

    drop(second);

    island.events.wait_for(&left("pc-dev"));
    assert_eq!(island.link_of("any"), connected("pc"));
}

#[test]
fn only_the_second_failure_to_open_the_port_is_shown() {
    for (failures, opens) in [(1, true), (usize::MAX, false)] {
        let mut setup = Setup::new("mac").listens();
        setup.network.without_address = failures;
        setup.timings.retry = [LONG; 5];
        let island = setup.start();
        let mut last = ListenerStatus::Waiting;
        eventually("an end of the tries", || {
            last = island.hub.status().listener;
            last != ListenerStatus::Waiting
        });
        assert_eq!(last == ListenerStatus::Listening, opens, "{last:?}");
        assert_stays(|| island.hub.status().listener);
        assert_eq!(island.network.listens.load(SeqCst), 2);
    }
}
