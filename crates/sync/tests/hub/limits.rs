use std::io::Write;

use magic_island_domain::limits::{LimitKind, LimitWindow};
use magic_island_domain::period::Period;
use magic_island_domain::session::Provider;
use magic_island_island::MachineLimits;
use magic_island_sync::Message;

use super::support::*;

fn claude(used_percent: f64) -> Vec<MachineLimits> {
    vec![MachineLimits {
        provider: Provider::Claude,
        windows: vec![LimitWindow {
            kind: LimitKind::FiveHour,
            used_percent,
            window_minutes: LimitKind::FiveHour.minutes(),
            resets_at: None,
        }],
    }]
}

#[test]
fn only_the_named_machine_gets_limits_and_its_own_ones_are_heard_after_it_joined() {
    let island = Setup::new("mac").listens().start();
    let mut peer = Peer::greet(island.connection(), "pc");
    let line = Message::Limits(claude(7.0)).to_line().unwrap();
    peer.stream.write_all(line.as_bytes()).unwrap();
    let heard = Event::Limits("pc".to_string(), claude(7.0));
    island.events.wait_for(&heard);
    assert_eq!(island.events.all(), [heard]);
    assert_eq!(island.events.joined.lock().unwrap()[0].2, 0);

    island.hub.limits("stranger", &claude(1.0));
    for limits in [claude(2.0), Vec::new()] {
        island.hub.limits("PC", &limits);
        assert_eq!(peer.read(), Some(Message::Limits(limits)));
    }
    peer.send_view(Period::Today);
    island.events.wait_for(&view("pc", Period::Today));
}
