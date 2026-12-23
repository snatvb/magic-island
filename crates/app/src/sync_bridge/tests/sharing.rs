use std::path::PathBuf;

use magic_island_pricing::{ModelPrice, PriceSettings};
use magic_island_settings::{Settings, SharedBook, SharedNews, SharedParts};
use magic_island_ui_app::settings_window::ShareControl;

use super::*;
use crate::sync_bridge::BridgeControl;

fn view_with(prices: &[(&str, f64)]) -> ViewSettings {
    let price = |input| ModelPrice {
        input,
        ..ModelPrice::default()
    };
    let prices = prices
        .iter()
        .map(|(model, input)| (model.to_string(), price(*input).into()));
    ViewSettings {
        prices: PriceSettings {
            prices: prices.collect(),
            ..PriceSettings::default()
        },
        ..ViewSettings::default()
    }
}

fn news_with(text: &str) -> SharedNews {
    let mut book = SharedBook::default();
    let parts = SharedParts::SETTINGS;
    book.observe(&Settings::from_toml(text).unwrap(), parts, 1);
    SharedNews {
        parts,
        entries: book.entries(parts),
    }
}

fn copies(control: &BridgeControl) -> Vec<(String, usize, SharedNews)> {
    let copies = control.copies().into_iter();
    copies
        .map(|copy| (copy.name, copy.differing_prices, copy.shared))
        .collect()
}

#[test]
fn a_machine_is_known_by_its_prices_and_settings_until_it_leaves() {
    let desk = Desk::new();
    let control = BridgeControl(Arc::clone(&desk.bridge));
    let nothing = SharedNews::default();
    assert_eq!(copies(&control), []);

    desk.hub_events.view("mac", view_with(&[("a", 1.0)]));
    assert_eq!(copies(&control), [("mac".to_string(), 0, nothing)]);
    let mut output = desk.bridge.peer_output();
    output.own_view(view_with(&[("a", 2.0), ("b", 2.0)]));
    assert_eq!(copies(&control)[0].1, 2);
    assert!(!control.take_news());

    let news = news_with("period = \"7d\"\n");
    desk.hub_events.shared("mac", news.clone());
    assert!(control.take_news());
    assert!(!control.take_news());
    assert_eq!(copies(&control), [("mac".to_string(), 2, news)]);

    desk.hub_events.left("mac");
    assert_eq!(copies(&control), []);
}

#[test]
fn a_new_link_starts_without_what_the_old_one_said() {
    let desk = Desk::new();
    let control = BridgeControl(Arc::clone(&desk.bridge));
    let icon = MachineIcon::Laptop;
    desk.hub_events.joined("mac", icon, None);
    desk.hub_events
        .shared("mac", news_with("period = \"7d\"\n"));
    desk.hub_events.joined("mac", icon, None);
    desk.hub_events.view("mac", view_with(&[]));
    let nothing = SharedNews::default();
    assert_eq!(copies(&control), [("mac".to_string(), 0, nothing)]);
}

#[test]
fn machines_are_forgotten_when_the_hub_starts_again() {
    let desk = Desk::new();
    let control = BridgeControl(Arc::clone(&desk.bridge));
    desk.hub_events.view("mac", view_with(&[]));
    desk.bridge.apply(&named(Some("laptop")));
    assert_eq!(copies(&control), []);
}

#[test]
fn shared_settings_reach_a_machine_that_connects_to_a_restarted_hub() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let desk = Desk::switched_off(Arc::new(OnlyMac(Some(address))));
    let control = BridgeControl(Arc::clone(&desk.bridge));
    let news = news_with("period = \"7d\"\n");
    control.share(news.clone());

    desk.bridge.apply(&named(Some("pc")));
    let mut mac = Mac::dialled(listener);
    assert_eq!(mac.read(), hello("pc"));
    assert_eq!(mac.read(), Message::Shared(Box::new(news)));

    control.share(SharedNews::default());
    assert_eq!(mac.read(), Message::Shared(Box::default()));
}

#[test]
fn the_book_is_kept_in_its_file_and_edits_are_stamped_with_the_clock() {
    let desk = Desk::new();
    let control = BridgeControl(Arc::clone(&desk.bridge));
    assert_eq!(control.now(), local(22, 12, 0).timestamp_millis());
    let folder = std::env::temp_dir().join(format!("magic-island-book-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file: PathBuf = folder.join("shared-settings.toml");
    desk.bridge.keep_shared_settings_in(file.clone());
    assert_eq!(control.stored_book(), SharedBook::default());

    let mut book = SharedBook::default();
    book.merge(
        &news_with("period = \"7d\"\n").entries,
        SharedParts::SETTINGS,
    );
    control.store_book(&book);
    assert_eq!(control.stored_book(), book);

    std::fs::write(&file, "entries = 5").unwrap();
    assert_eq!(control.stored_book(), SharedBook::default());
    std::fs::remove_dir_all(&folder).unwrap();
}
