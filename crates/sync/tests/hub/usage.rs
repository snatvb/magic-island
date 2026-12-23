use std::io::Write;

use magic_island_domain::period::{Period, UsagePeriod};
use magic_island_island::usage::UsageParts;
use magic_island_sync::Message;

use super::support::*;

fn report(period: UsagePeriod) -> UsageParts {
    UsageParts {
        period,
        complete: true,
        points: Vec::new(),
        models: Vec::new(),
        cache_savings_usd: 0.0,
    }
}

#[test]
fn every_linked_machine_is_asked_and_only_the_named_one_gets_the_report() {
    let (host, address) = peer_host();
    let island = Setup::new("mac").listens().dials("nas", address).start();
    let mut nas = Peer::greet(dialled(&host), "nas-box");
    let mut pc = Peer::greet(island.connection(), "pc");
    pc.send_view(Period::Today);
    nas.send_view(Period::Today);
    for name in ["pc", "nas-box"] {
        island.events.wait_for(&view(name, Period::Today));
    }

    island.hub.ask_usage(UsagePeriod::Days7);
    for peer in [&mut pc, &mut nas] {
        assert_eq!(peer.read(), Some(Message::UsageWanted(UsagePeriod::Days7)));
    }

    island.hub.usage("stranger", &report(UsagePeriod::Hours24));
    island.hub.usage("PC", &report(UsagePeriod::Days7));
    island.hub.ask_usage(UsagePeriod::Days30);
    let answer = Message::Usage(Box::new(report(UsagePeriod::Days7)));
    let wish = Message::UsageWanted(UsagePeriod::Days30);
    let mut heard = [pc.read().unwrap(), pc.read().unwrap()];
    if heard[0] == wish {
        heard.reverse();
    }
    assert_eq!(heard, [answer, wish.clone()]);
    assert_eq!(nas.read(), Some(wish));
}

#[test]
fn a_wish_and_a_report_of_a_machine_are_heard_under_its_name() {
    let island = Setup::new("mac").listens().start();
    let mut peer = Peer::greet(island.connection(), "pc");
    for message in [
        Message::UsageWanted(UsagePeriod::Days30),
        Message::Usage(Box::new(report(UsagePeriod::Hours24))),
    ] {
        let line = message.to_line().unwrap();
        peer.stream.write_all(line.as_bytes()).unwrap();
    }
    let answer = Event::Usage("pc".to_string(), report(UsagePeriod::Hours24));
    island.events.wait_for(&answer);
    let wish = Event::UsageWanted("pc".to_string(), UsagePeriod::Days30);
    assert_eq!(island.events.all(), [wish, answer]);
    assert_eq!(island.events.joined.lock().unwrap()[0].2, 0);
}

#[test]
fn a_linked_machine_is_asked_after_its_second_island_left() {
    let island = Setup::new("mac").listens().start();
    let mut first = Peer::greet(island.connection(), "pc");
    first.send_view(Period::Today);
    island.events.wait_for(&view("pc", Period::Today));
    let mut second = Peer::greet(island.connection(), "pc-dev");
    second.send_view(Period::Today);
    island.events.wait_for(&view("pc-dev", Period::Today));
    drop(second);
    island.events.wait_for(&left("pc-dev"));

    island.hub.ask_usage(UsagePeriod::Days7);

    assert_eq!(first.read(), Some(Message::UsageWanted(UsagePeriod::Days7)));
}
