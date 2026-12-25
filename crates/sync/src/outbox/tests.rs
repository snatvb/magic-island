use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

use magic_island_domain::period::UsagePeriod;
use magic_island_domain::session::Provider;
use magic_island_protocol::{MachineWish, ViewSettings};
use magic_island_settings::{MachineIcon, SharedNews, SharedParts};

use magic_island_update::{UpdateProgress, UpdateStep, Version};

use super::Outbox;
use crate::fixtures::{empty_usage, idle_snapshot, week_limits};
use crate::{MachineState, Message};

#[test]
fn the_newest_limits_go_after_the_view_and_before_the_state() {
    let outbox = Outbox::default();
    let state = MachineState::of(&idle_snapshot());
    let newest = vec![week_limits(Provider::Codex, 2)];
    outbox.state(state.clone());
    outbox.limits(&[week_limits(Provider::Claude, 1)]);
    outbox.limits(&newest);
    outbox.view(&ViewSettings::default());

    let mut contents = outbox.contents();
    let sent: Vec<Message> = std::iter::from_fn(|| contents.take_next()).collect();
    let expected = [
        Message::View(Box::default()),
        Message::Limits(newest),
        Message::State(Box::new(state)),
    ];
    assert_eq!(sent, expected);
}

#[test]
fn the_newest_usage_wish_goes_before_the_limits_and_the_newest_report_last() {
    let outbox = Outbox::default();
    let state = MachineState::of(&idle_snapshot());
    for period in [UsagePeriod::Days7, UsagePeriod::Days30] {
        outbox.usage(&empty_usage(period));
        outbox.ask_usage(period);
    }
    outbox.state(state.clone());
    outbox.limits(&[]);
    outbox.view(&ViewSettings::default());

    let mut contents = outbox.contents();
    let sent: Vec<Message> = std::iter::from_fn(|| contents.take_next()).collect();
    let expected = [
        Message::View(Box::default()),
        Message::UsageWanted(UsagePeriod::Days30),
        Message::Limits(Vec::new()),
        Message::State(Box::new(state)),
        Message::Usage(Box::new(empty_usage(UsagePeriod::Days30))),
    ];
    assert_eq!(sent, expected);
}

#[test]
fn the_newest_shared_settings_go_after_the_view_and_are_something_to_send_alone() {
    let outbox = Outbox::default();
    let newest = SharedNews {
        parts: SharedParts::PRICES,
        ..SharedNews::default()
    };
    outbox.shared(&SharedNews::default());
    outbox.shared(&newest);
    assert!(!outbox.contents().is_empty());
    outbox.ask_usage(UsagePeriod::Days7);
    outbox.view(&ViewSettings::default());

    let mut contents = outbox.contents();
    let sent: Vec<Message> = std::iter::from_fn(|| contents.take_next()).collect();
    let expected = [
        Message::View(Box::default()),
        Message::Shared(Box::new(newest)),
        Message::UsageWanted(UsagePeriod::Days7),
    ];
    assert_eq!(sent, expected);
}

#[test]
fn the_newest_wishes_go_before_the_usage_wish_and_each_is_something_to_send_alone() {
    let name = |name: &str| MachineWish::Name(name.to_string());
    for wish in [name("mini"), MachineWish::Icon(MachineIcon::Cloud)] {
        let outbox = Outbox::default();
        outbox.want(wish);
        assert!(!outbox.contents().is_empty());
    }
    let outbox = Outbox::default();
    for wish in [
        name("mini"),
        MachineWish::Icon(MachineIcon::Cloud),
        name("office"),
        MachineWish::Icon(MachineIcon::Home),
    ] {
        outbox.want(wish);
    }
    outbox.ask_usage(UsagePeriod::Days7);

    let mut contents = outbox.contents();
    let sent: Vec<Message> = std::iter::from_fn(|| contents.take_next()).collect();
    let expected = [
        Message::IconWanted(Some(MachineIcon::Home)),
        Message::NameWanted(Some("office".to_string())),
        Message::UsageWanted(UsagePeriod::Days7),
    ];
    assert_eq!(sent, expected);
}

#[test]
fn a_usage_wish_or_report_alone_is_something_to_send() {
    let wish = Outbox::default();
    wish.ask_usage(UsagePeriod::Days7);
    let report = Outbox::default();
    report.usage(&empty_usage(UsagePeriod::Days7));
    for outbox in [wish, report] {
        assert!(!outbox.contents().is_empty());
    }
}

#[test]
fn a_ping_that_is_due_goes_before_what_waits_to_be_sent() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let connection = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let outbox = Outbox::default();
    assert!(outbox.connect(Arc::new(connection)));
    let state = MachineState::of(&idle_snapshot());
    outbox.state(state.clone());

    let due = Instant::now();
    assert_eq!(outbox.next(due), Some(Message::Ping));
    let later = due + Duration::from_secs(60);
    assert_eq!(outbox.next(later), Some(Message::State(Box::new(state))));
}

#[test]
fn the_newest_update_wish_goes_before_a_name_that_would_end_the_link_and_the_state_after_it() {
    let version = |text| Version::parse(text).unwrap();
    let state = |step| {
        let version = version("0.14.1");
        Some(UpdateProgress { version, step })
    };
    let outbox = Outbox::default();
    outbox.update_state(None);
    assert!(!outbox.contents().is_empty(), "nothing to tell is news too");
    outbox.want(MachineWish::Name("mini".to_string()));
    outbox.update_state(state(UpdateStep::Downloading));
    outbox.update_state(state(UpdateStep::Installing));
    for wished in ["0.14.1", "0.14.2"] {
        outbox.want(MachineWish::Update(version(wished)));
    }

    let mut contents = outbox.contents();
    let sent: Vec<Message> = std::iter::from_fn(|| contents.take_next()).collect();
    let expected = [
        Message::UpdateWanted(Some(version("0.14.2"))),
        Message::NameWanted(Some("mini".to_string())),
        Message::UpdateState(state(UpdateStep::Installing)),
    ];
    assert_eq!(sent, expected);
}
