use std::io::Write;
use std::thread;
use std::time::Duration;

use magic_island_domain::period::Period;
use magic_island_sync::LinkStatus;

use super::support::*;

const LANES: usize = 4;
const ROUNDS_PER_LANE: usize = 6;

fn in_lanes(round: impl Fn(usize) + Sync) {
    thread::scope(|scope| {
        for lane in 0..LANES {
            let round = &round;
            scope.spawn(move || {
                for number in 0..ROUNDS_PER_LANE {
                    round(lane + number);
                }
            });
        }
    });
}

fn assert_states_pass(mac: &Island, pc: &Island) {
    mac.hub.state("pc", &snapshot(1));
    pc.hub.state("mac", &snapshot(2));
    pc.events.wait_for(&Event::State("mac".into(), 1.0));
    mac.events.wait_for(&Event::State("pc".into(), 2.0));
}

fn settle<T: PartialEq + std::fmt::Debug>(
    observed: impl Fn() -> T,
    is_settled: impl Fn(&T) -> bool,
) {
    eventually("a settled pair", || {
        let before = observed();
        is_settled(&before) && {
            thread::sleep(QUIET);
            observed() == before
        }
    });
    assert_stays(observed);
}

#[test]
fn two_machines_that_dial_each_other_keep_the_link_of_the_smaller_name() {
    in_lanes(|round| {
        let (to_mac, to_pc) = (Relay::start(), Relay::start());
        let mac = Setup::new("mac")
            .dials("pc-host", to_pc.address)
            .listens_behind(&to_mac);
        let pc = Setup::new("pc")
            .dials("mac-host", to_mac.address)
            .listens_behind(&to_pc);
        let (mac, pc) = if round % 2 == 0 {
            let mac = mac.start();
            (mac, pc.start())
        } else {
            let pc = pc.start();
            (mac.start(), pc)
        };
        let observed = || {
            let events = (mac.events.all(), pc.events.all());
            (to_pc.counts(), to_mac.counts(), events)
        };

        settle(observed, |((_, kept), (dialled, closed), _)| {
            (*kept, *closed) == (1, 0) && *dialled > 0
        });

        let left_before = (mac.events.left_count(), pc.events.left_count());
        assert_states_pass(&mac, &pc);
        assert_eq!((to_pc.counts().1, to_mac.counts().1), (1, 0));
        let left_after = (mac.events.left_count(), pc.events.left_count());
        assert_eq!(left_after, left_before);
    });
}

#[test]
fn two_entries_for_one_machine_keep_one_link() {
    in_lanes(|_| {
        let relay = Relay::start();
        let mac = Setup::new("mac")
            .dials("pc", relay.address)
            .dials("pc-alias", relay.address)
            .start();
        let pc = Setup::new("pc").listens_behind(&relay).start();
        let observed = || (relay.counts(), mac.lookups(), pc.events.all());
        settle(observed, |((opened, open), _, _)| *opened > 1 && *open == 1);
        assert_states_pass(&mac, &pc);
        for host in ["pc", "pc-alias"] {
            let link = mac.link_of(host);
            assert!(matches!(link, LinkStatus::Connected { .. }), "{link:?}");
        }
    });
}

#[test]
fn entries_that_know_their_common_machine_dial_it_in_turn() {
    let (hosts, addresses): (Vec<_>, Vec<_>) = [peer_host(), peer_host()].into_iter().unzip();
    let _island = Setup::new("mac")
        .dials("pc", addresses[0])
        .dials("pc-alias", addresses[1])
        .start();
    let both: Vec<_> = hosts
        .iter()
        .map(|host| Peer::greet(dialled(host), "pc"))
        .collect();
    drop(both);

    let mut seen = [false; 2];
    eventually("each entry has dialled in its turn", || {
        let mut held = Vec::new();
        eventually("a dial", || {
            held.extend((0..2).filter_map(|entry| Some((entry, hosts[entry].accept().ok()?))));
            !held.is_empty()
        });
        thread::sleep(QUIET);
        assert!(hosts.iter().all(|host| host.accept().is_err()));
        assert_eq!(held.len(), 1);
        seen[held[0].0] = true;
        seen == [true; 2]
    });
}

#[test]
fn a_second_link_from_the_same_side_replaces_the_first() {
    let island = Setup::new("mac").listens().start();
    let mut first = Peer::greet(island.connection(), "PC");
    first.send_view(Period::Today);
    island.events.wait_for(&view("PC", Period::Today));

    let mut second = Peer::greet(island.connection(), "pc");
    assert_eq!(first.read(), None);
    second.send_view(Period::Days7);
    island.events.wait_for(&view("PC", Period::Days7));
    island.hub.state("pc", &snapshot(3));
    assert_eq!(second.read(), Some(state(3)));
    assert_eq!(island.events.left_count(), 0);

    drop(second);
    island.events.wait_for(&Event::Left("PC".into()));
    assert_stays(|| island.events.all());
    assert_eq!(island.events.left_count(), 1);
}

#[test]
fn links_from_both_sides_leave_the_one_the_smaller_name_opened() {
    for (peer, ours_stays) in [("pc", true), ("air", false), ("AIR", false)] {
        let (host, address) = peer_host();
        let mut setup = Setup::new("mac").dials("host", address).listens();
        setup.timings.retry[4] = PATIENCE * 3;
        setup.timings.steady = QUIET / 2;
        let island = setup.start();
        let mut opened_by_us = Peer::greet(dialled(&host), peer);
        opened_by_us.send_view(Period::Today);
        island.events.wait_for(&view(peer, Period::Today));

        let mut accepted = Peer::greet(island.connection(), peer);
        let (mut kept, mut closed) = if ours_stays {
            (opened_by_us, accepted)
        } else {
            accepted.send_view(Period::Days7);
            (accepted, opened_by_us)
        };
        assert_eq!(closed.read(), None, "{peer}");
        drop(closed);
        kept.send_view(Period::Days30);
        island.events.wait_for(&view(peer, Period::Days30));
        assert_stays(|| island.lookups());
        assert_eq!(island.events.left_count(), 0, "{peer}");

        drop(kept);
        island.events.wait_for(&Event::Left(peer.into()));
        dialled(&host);
    }
}

#[test]
fn messages_of_a_replaced_link_are_dropped() {
    let island = Setup::new("mac")
        .listens()
        .reacts(|_, _| thread::sleep(Duration::from_millis(1)))
        .start();
    let mut old = Peer::greet(island.connection(), "pc");
    let burst = view_line(Period::Today).repeat(5000);
    let mut stream = old.stream.try_clone().unwrap();
    let writing = thread::spawn(move || drop(stream.write_all(burst.as_bytes())));
    island.events.wait_for(&view("pc", Period::Today));

    let mut new = Peer::greet(island.connection(), "pc");
    new.send_view(Period::Days7);
    let newest = view("pc", Period::Days7);
    island.events.wait_for(&newest);

    assert_stays(|| island.events.all().last().cloned());
    assert_eq!(island.events.all().last(), Some(&newest));
    assert!(
        island.events.all().len() < 5000,
        "the burst ended too early"
    );
    while old.read().is_some() {}
    writing.join().unwrap();
}
