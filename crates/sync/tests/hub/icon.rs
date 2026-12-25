use std::io::{BufRead, BufReader, Write};

use magic_island_domain::period::{Period, UsagePeriod};
use magic_island_protocol::{MachineWish, WishRefusal};
use magic_island_settings::MachineIcon;
use magic_island_sync::{LinkStatus, Message};

use super::support::*;

#[test]
fn machines_tell_each_other_their_icons_before_anything_else() {
    for (icon_field, icon) in [
        (r#","icon":"home""#, MachineIcon::Home),
        ("", MachineIcon::Desktop),
    ] {
        let (pc, address) = peer_host();
        let island = Setup::new("mac").dials("pc-host", address).start();
        let mut stream = dialled(&pc);
        let hello = format!(r#"{{"hello":{{"version":3,"name":"pc"{icon_field}}}}}"#);
        let view = view_line(Period::Today);
        write!(stream, "{hello}\n{view}").unwrap();

        let mut line = String::new();
        BufReader::new(&stream).read_line(&mut line).unwrap();
        let Message::Hello(own) = Message::from_line(&line).unwrap() else {
            panic!("not a hello: {line}");
        };
        assert_eq!(own.icon, MachineIcon::Server);

        let connected = LinkStatus::Connected {
            name: "pc".to_string(),
            icon,
            takes_icon: false,
            takes_name: false,
            renaming_to: None,
            last_change: None,
        };
        island.wait_for_link("pc-host", &connected);
        island.events.wait_for(&view_event());
        let joined = island.events.joined.lock().unwrap().clone();
        assert_eq!(joined, [("pc".to_string(), icon, 0)]);
    }
}

#[test]
fn a_machine_that_comes_back_under_another_name_tells_its_former_one() {
    let island = Setup::new("mac").listens().start();
    for (name, former_names) in [
        ("pc", &[][..]),
        ("pc", &[]),
        ("office", &["pc"]),
        ("office", &["pc"]),
    ] {
        let lefts = island.events.left_count();
        let mut peer = Peer::greet(island.connection(), name);
        peer.send_view(Period::Today);
        island.events.wait_for(&view(name, Period::Today));
        drop(peer);
        eventually("the end of the link", || island.events.left_count() > lefts);
        assert_eq!(*island.events.former_names.lock().unwrap(), former_names);
    }
}

#[test]
fn a_wished_icon_goes_to_a_machine_that_takes_it_and_no_other_hears_of_it() {
    let wish = Message::IconWanted(Some(MachineIcon::Cloud));
    let period = UsagePeriod::Days7;
    for (takes_icon, shown, heard) in [
        (true, MachineIcon::Cloud, vec![wish]),
        (false, MachineIcon::Home, vec![]),
    ] {
        let (pc, address) = peer_host();
        let island = Setup::new("mac").dials("pc-host", address).start();
        let fields = format!(r#""name":"pc","icon":"home","takes_icon":{takes_icon}"#);
        let mut peer = Peer::greet_with(dialled(&pc), &fields);
        let connected = |icon| LinkStatus::Connected {
            name: "pc".to_string(),
            icon,
            takes_icon,
            takes_name: false,
            renaming_to: None,
            last_change: None,
        };
        island.wait_for_link("pc-host", &connected(MachineIcon::Home));

        let want = |host, icon| island.hub.want(host, MachineWish::Icon(icon));
        let not_reachable = Err(WishRefusal::NotReachable);
        assert_eq!(want("nobody", MachineIcon::Gamepad), not_reachable);
        let answer = if takes_icon { Ok(()) } else { not_reachable };
        assert_eq!(want("PC-host", MachineIcon::Cloud), answer);
        assert_eq!(island.link_of("pc-host"), connected(shown));
        island.hub.ask_usage(period);
        for message in heard.into_iter().chain([Message::UsageWanted(period)]) {
            assert_eq!(peer.read(), Some(message));
        }
    }
}

#[test]
fn a_wished_icon_is_told_and_an_unknown_one_does_not_end_the_link() {
    let island = Setup::new("mac").listens().start();
    let mut peer = Peer::greet(island.connection(), "pc");
    for word in ["toaster", "cloud"] {
        let line = format!("{{\"icon_wanted\":{{\"icon\":\"{word}\"}}}}\n");
        peer.stream.write_all(line.as_bytes()).unwrap();
    }
    peer.send_view(Period::Today);
    island.events.wait_for(&view_event());
    let told = Event::Wanted("pc".to_string(), MachineWish::Icon(MachineIcon::Cloud));
    assert_eq!(island.events.all(), [told, view_event()]);
}

fn view_event() -> Event {
    view("pc", Period::Today)
}
