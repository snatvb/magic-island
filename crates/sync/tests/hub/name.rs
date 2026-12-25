use std::io::Write;

use magic_island_domain::period::{Period, UsagePeriod};
use magic_island_protocol::{MachineWish, WishRefusal};
use magic_island_sync::{LinkStatus, Message};

use super::support::*;

fn name(name: &str) -> MachineWish {
    MachineWish::Name(name.to_string())
}

fn renaming_to(island: &Island, host: &str) -> Option<String> {
    match island.link_of(host) {
        LinkStatus::Connected { renaming_to, .. } => renaming_to,
        other => panic!("not connected: {other:?}"),
    }
}

fn is_connected_as(island: &Island, host: &str, expected: &str) -> bool {
    matches!(island.link_of(host), LinkStatus::Connected { name, .. } if name == expected)
}

#[test]
fn a_name_goes_only_to_a_machine_that_takes_it_and_a_taken_one_to_nobody() {
    let wish = Message::NameWanted(Some("office".to_string()));
    let period = UsagePeriod::Days7;
    for (abilities, answer, shown, heard) in [
        (
            r#""takes_icon":true,"takes_name":true"#,
            Ok(()),
            Some("office"),
            vec![wish],
        ),
        (
            r#""takes_icon":true"#,
            Err(WishRefusal::NotReachable),
            None,
            vec![],
        ),
    ] {
        let (pc, address) = peer_host();
        let island = Setup::new("mac").dials("pc-host", address).start();
        let mut peer = Peer::greet_with(dialled(&pc), &format!(r#""name":"pc",{abilities}"#));
        eventually("the link", || is_connected_as(&island, "pc-host", "pc"));

        assert!(island.hub.want("pc-host", name("Mac")).is_err());
        assert_eq!(island.hub.want("PC-host", name("office")), answer);
        assert_eq!(renaming_to(&island, "pc-host").as_deref(), shown);
        assert!(is_connected_as(&island, "pc-host", "pc"));
        island.hub.ask_usage(period);
        for message in heard.into_iter().chain([Message::UsageWanted(period)]) {
            assert_eq!(peer.read(), Some(message));
        }
    }
}

#[test]
fn a_wished_name_is_told_unless_a_linked_machine_has_it_and_nonsense_is_ignored() {
    let log = LogFile::open();
    let island = Setup::new("renamed-mac").listens().start();
    let mut other = Peer::greet(island.connection(), "linked-tv");
    other.send_view(Period::Today);
    island.events.wait_for(&view("linked-tv", Period::Today));
    let mut asker = Peer::greet(island.connection(), "asking-pc");
    for value in [
        r#""Linked-TV""#,
        r#""Linked-TV""#,
        r#""linked-tv""#,
        r#"" ASKING-pc""#,
        r#""a/b""#,
        r#""  ""#,
        "5",
        r#""Renamed-Mac""#,
        r#""office""#,
    ] {
        let line = format!("{{\"name_wanted\":{{\"name\":{value}}}}}\n");
        asker.stream.write_all(line.as_bytes()).unwrap();
    }
    asker.send_view(Period::Days7);
    island.events.wait_for(&view("asking-pc", Period::Days7));

    let told = |wish| Event::Wanted("asking-pc".to_string(), wish);
    let expected = [
        view("linked-tv", Period::Today),
        told(name("Renamed-Mac")),
        told(name("office")),
        view("asking-pc", Period::Days7),
    ];
    assert_eq!(island.events.all(), expected);
    assert_eq!(log.lines_with("asking-pc asks for the name Linked-TV"), 1);
    assert_eq!(log.lines_with("asking-pc asks for the name ASKING-pc"), 1);
    assert_eq!(log.lines_with("asking-pc asks for the name"), 2);
}

#[test]
fn a_machine_we_renamed_is_dialled_again_without_a_growing_pause() {
    let (pc, address) = peer_host();
    let mut setup = Setup::new("mac").dials("pc-host", address);
    setup.timings.retry = [LONG; 5];
    setup.timings.retry[0] = TIMINGS.retry[0];
    let mac = setup.start();
    for (present, wished) in [("pc", "office"), ("office", "study"), ("study", "attic")] {
        let fields = format!(r#""name":"{present}","takes_name":true"#);
        let _peer = Peer::greet_with(dialled(&pc), &fields);
        eventually("the link", || is_connected_as(&mac, "pc-host", present));
        assert_eq!(mac.hub.want("pc-host", name(wished)), Ok(()));
    }
}

#[test]
fn a_former_name_is_told_though_the_first_link_ended_before_its_first_message() {
    let (pc, address) = peer_host();
    let mac = Setup::new("mac").dials("pc-host", address).start();
    let greets = |name| Peer::greet(dialled(&pc), name);
    let mut old = greets("mini");
    old.send_view(Period::Today);
    mac.events.wait_for(&view("mini", Period::Today));
    drop(old);
    drop(greets("office"));
    let mut lasting = greets("office");
    lasting.send_view(Period::Days7);
    mac.events.wait_for(&view("office", Period::Days7));
    assert_eq!(*mac.events.former_names.lock().unwrap(), ["mini"]);
}

#[test]
fn a_renamed_machine_comes_back_under_the_wished_name_and_tells_the_former_one() {
    let relay = Relay::start();
    let mac = Setup::new("mac").dials("pc-host", relay.address).start();
    let pc = Setup::new("pc").listens_behind(&relay).start();
    eventually("the link", || is_connected_as(&mac, "pc-host", "pc"));

    assert_eq!(mac.hub.want("pc-host", name("office")), Ok(()));
    let wish = Event::Wanted("mac".to_string(), name("office"));
    pc.events.wait_for(&wish);
    assert_eq!(renaming_to(&mac, "pc-host").as_deref(), Some("office"));

    pc.hub.stop();
    let renamed = Setup::new("office")
        .listens_behind(&relay)
        .view(Period::Today)
        .start();
    mac.events.wait_for(&view("office", Period::Today));
    assert!(is_connected_as(&mac, "pc-host", "office"));
    assert_eq!(renaming_to(&mac, "pc-host"), None);
    assert_eq!(*mac.events.former_names.lock().unwrap(), ["pc"]);
    renamed.hub.stop();
}
