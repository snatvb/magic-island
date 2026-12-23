use std::io::Write;

use magic_island_settings::{SharedEntries, SharedNews, SharedParts};
use magic_island_sync::Message;

use super::support::*;

fn news(parts: SharedParts) -> SharedNews {
    SharedNews {
        parts,
        entries: SharedEntries::new(),
    }
}

fn message(news: &SharedNews) -> Message {
    Message::Shared(Box::new(news.clone()))
}

#[test]
fn shared_settings_reach_linked_machines_and_the_ones_that_come_later() {
    let island = Setup::new("mac").listens().start();
    let mut early = Peer::greet(island.connection(), "pc");
    early
        .stream
        .write_all(
            message(&news(SharedParts::SETTINGS))
                .to_line()
                .unwrap()
                .as_bytes(),
        )
        .unwrap();
    let heard = Event::Shared("pc".to_string(), news(SharedParts::SETTINGS));
    island.events.wait_for(&heard);

    let own = news(SharedParts::PRICES);
    island.hub.own_shared(own.clone());
    assert_eq!(early.read(), Some(message(&own)));

    let mut late = Peer::greet(island.connection(), "tv");
    assert_eq!(late.read(), Some(message(&own)));
}
