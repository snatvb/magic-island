use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use magic_island_domain::period::Period;
use magic_island_sync::{Hub, Message};

use super::support::*;

fn sent(period: Period) -> Option<Message> {
    Some(Message::View(Box::new(view_of(period))))
}

#[test]
fn a_listener_that_starts_late_is_found_and_both_exchange_views_and_states() {
    let relay = Relay::start();
    let mac = Setup::new("mac")
        .dials("pc-host", relay.address)
        .view(Period::Days30)
        .start();
    eventually("retries", || mac.lookups() >= 7);
    assert_eq!(mac.events.all(), []);

    let pc = Setup::new("pc")
        .listens_behind(&relay)
        .view(Period::Days7)
        .start();
    pc.events.wait_for(&view("mac", Period::Days30));
    mac.events.wait_for(&view("pc", Period::Days7));
    pc.hub.state("mac", &snapshot(5));
    mac.hub.state("PC", &snapshot(6));

    mac.events.wait_for(&Event::State("pc".into(), 5.0));
    pc.events.wait_for(&Event::State("mac".into(), 6.0));
    assert_eq!((mac.events.all().len(), pc.events.all().len()), (2, 2));
}

#[test]
fn a_peer_that_comes_back_is_linked_again_and_gets_the_view_again() {
    let (pc, address) = peer_host();
    let island = Setup::new("mac")
        .dials("pc-host", address)
        .view(Period::Days7)
        .start();
    let mut first = Peer::greet(dialled(&pc), "pc");
    assert_eq!(first.read(), sent(Period::Days7));
    first.send_view(Period::Today);
    island.events.wait_for(&view("pc", Period::Today));
    drop(first);

    let mut second = Peer::greet(dialled(&pc), "pc");
    assert_eq!(second.read(), sent(Period::Days7));
    second.send_view(Period::Days30);
    island.events.wait_for(&view("pc", Period::Days30));

    let expected = [
        view("pc", Period::Today),
        left("pc"),
        view("pc", Period::Days30),
    ];
    assert_eq!(island.events.all(), expected);
}

#[test]
fn only_the_named_machine_gets_a_state_and_everyone_gets_a_new_view() {
    let island = Setup::new("mac").listens().start();
    let mut peers = ["pc", "tv"].map(|name| {
        let mut peer = Peer::greet(island.connection(), name);
        peer.send_view(Period::Today);
        island.events.wait_for(&view(name, Period::Today));
        peer
    });

    island.hub.state("stranger", &snapshot(1));
    island.hub.state("pc", &snapshot(2));
    assert_eq!(peers[0].read(), Some(state(2)));
    island.hub.own_view(view_of(Period::Days7));

    for peer in &mut peers {
        assert_eq!(peer.read(), sent(Period::Days7));
    }
}

#[test]
fn callbacks_may_call_the_hub() {
    let (pc, address) = peer_host();
    let island = Setup::new("mac")
        .dials("pc-host", address)
        .reacts(|hub, _| {
            hub.state("pc", &snapshot(7));
            hub.own_view(view_of(Period::Days30));
        })
        .start();
    let mut peer = Peer::greet(dialled(&pc), "pc");
    peer.send_view(Period::Today);
    let answers = [peer.read(), peer.read()];
    assert!(answers.contains(&Some(state(7))), "{answers:?}");
    assert!(answers.contains(&sent(Period::Days30)), "{answers:?}");
    drop(peer);
    island.events.wait_for(&left("pc"));
    Peer::greet(dialled(&pc), "pc");
}

#[test]
fn a_new_link_says_nothing_before_the_old_one_has_left() {
    let (release, released) = mpsc::channel::<()>();
    let released = Mutex::new(released);
    let (entered, leaving) = mpsc::channel();
    let hold_left = move |_: &Hub, event: &Event| {
        if matches!(event, Event::Left(_)) {
            entered.send(()).unwrap();
            let _ = released.lock().unwrap().recv_timeout(PATIENCE);
        }
    };
    let island = Setup::new("mac").listens().reacts(hold_left).start();
    let mut first = Peer::greet(island.connection(), "pc");
    first.send_view(Period::Today);
    island.events.wait_for(&view("pc", Period::Today));
    drop(first);
    leaving.recv_timeout(PATIENCE).unwrap();

    let mut second = Peer::greet(island.connection(), "pc");
    second.send_view(Period::Days7);
    let events = Arc::clone(&island.events);
    assert_stays(|| events.all().len());
    release.send(()).unwrap();

    events.wait_for(&view("pc", Period::Days7));
    let expected = [
        view("pc", Period::Today),
        left("pc"),
        view("pc", Period::Days7),
    ];
    assert_eq!(events.all(), expected);
}
