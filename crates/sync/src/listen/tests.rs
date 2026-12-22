use std::net::{IpAddr, Ipv4Addr};

use super::AddressTroubles;

fn address(last: u8) -> IpAddr {
    Ipv4Addr::new(100, 64, 0, last).into()
}

#[test]
fn a_reason_is_news_once_per_address_even_when_addresses_take_turns() {
    let mut troubles = AddressTroubles::default();
    let calls = [
        (1, "refused", true),
        (2, "refused", true),
        (1, "refused", false),
        (2, "refused", false),
        (1, "other version", true),
        (2, "refused", false),
        (1, "refused", true),
    ];
    for (number, (last, reason, news)) in calls.into_iter().enumerate() {
        let is_news = troubles.is_news(address(last), reason);
        assert_eq!(is_news, news, "call {number}");
    }
}

#[test]
fn only_the_first_of_sixteen_addresses_is_forgotten_for_a_new_one() {
    let mut troubles = AddressTroubles::default();
    for last in 1..=17 {
        assert!(troubles.is_news(address(last), "refused"));
    }
    assert_eq!(troubles.by_address.len(), 16);
    assert!(!troubles.is_news(address(2), "refused"));
    assert!(troubles.is_news(address(1), "refused"));
}
