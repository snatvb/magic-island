use std::io::{self, ErrorKind};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Arc, Weak};

use super::{AddressTroubles, knock_until_heard};
use crate::HubTimings;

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

fn pauses_of_the_wake(
    listener: &Weak<()>,
    answer: impl Fn() -> io::Result<()>,
    mut paused: impl FnMut(usize),
) -> Vec<u64> {
    let mut pauses = Vec::new();
    knock_until_heard(listener, HubTimings::default(), answer, |pause| {
        pauses.push(pause.as_secs());
        paused(pauses.len());
    });
    pauses
}

fn unreachable() -> io::Result<()> {
    Err(ErrorKind::TimedOut.into())
}

#[test]
fn the_wake_gives_up_after_ten_of_the_longest_pauses() {
    let listener = Arc::new(());
    let taken = pauses_of_the_wake(&Arc::downgrade(&listener), unreachable, |_| {});
    let expected = [vec![1, 2, 5, 10], vec![30; 10]].concat();
    assert_eq!(taken, expected);
}

#[test]
fn the_wake_ends_with_the_thread_of_the_listener() {
    let mut listener = Some(Arc::new(()));
    let watched = Arc::downgrade(listener.as_ref().unwrap());
    let taken = pauses_of_the_wake(&watched, unreachable, |count| {
        if count == 2 {
            listener = None;
        }
    });
    assert_eq!(taken, [1, 2]);
}

#[test]
fn the_wake_ends_when_the_port_answers_or_is_closed() {
    let listener = Arc::new(());
    let answers: [fn() -> io::Result<()>; 2] =
        [|| Ok(()), || Err(ErrorKind::ConnectionRefused.into())];
    for answer in answers {
        let taken = pauses_of_the_wake(&Arc::downgrade(&listener), answer, |_| {});
        assert_eq!(taken, [0; 0]);
    }
}
