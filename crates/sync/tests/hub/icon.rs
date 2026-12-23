use std::io::{BufRead, BufReader, Write};

use magic_island_domain::period::Period;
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
        let hello = format!(r#"{{"hello":{{"version":1,"name":"pc"{icon_field}}}}}"#);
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
            last_change: None,
        };
        island.wait_for_link("pc-host", &connected);
        island.events.wait_for(&view_event());
        let joined = island.events.joined.lock().unwrap().clone();
        assert_eq!(joined, [("pc".to_string(), icon, 0)]);
    }
}

fn view_event() -> Event {
    view("pc", Period::Today)
}
