use std::net::Ipv4Addr;
use std::time::Duration;

use magic_island_update::{UpdateFailure, UpdateStep};

use super::super::OpenedBy;
use super::*;
use crate::{HubSettings, PROTOCOL_VERSION};

const OTHER_PROTOCOL: u32 = PROTOCOL_VERSION + 1;
const FIVE_MINUTES: u64 = 300_000;

fn v(text: &str) -> Version {
    Version::parse(text).unwrap()
}

fn address(last: u8) -> IpAddr {
    Ipv4Addr::new(100, 64, 0, last).into()
}

fn mac_with(hosts: &[&str]) -> Registry {
    Registry::for_machines(&HubSettings {
        name: "mac".to_string(),
        icon: Default::default(),
        port: 1,
        connect: hosts.iter().map(|host| host.to_string()).collect(),
        accept: Vec::new(),
        version: v("0.14.1"),
        takes_update: true,
    })
}

fn hello(protocol: u32, name: &str, app: &str) -> Hello {
    Hello {
        version: protocol,
        app: Version::parse(app),
        takes_update: true,
        ..Hello::new(name, Default::default())
    }
}

fn told(app: &str, step: UpdateStep) -> Option<UpdateProgress> {
    let version = v(app);
    Some(UpdateProgress { version, step })
}

fn failure(app: &str) -> Option<UpdateProgress> {
    told(app, UpdateStep::Failed(UpdateFailure::Download))
}

struct Desk {
    registry: Registry,
    start: Instant,
}

impl Desk {
    fn new(hosts: &[&str]) -> Desk {
        Desk {
            registry: mac_with(hosts),
            start: Instant::now(),
        }
    }

    fn at(&self, millis: u64) -> Instant {
        self.start + Duration::from_millis(millis)
    }

    fn want(&self, host: &str, app: &str, millis: u64) -> Result<(), WishRefusal> {
        let wish = MachineWish::Update(v(app));
        self.registry.want(host, wish, self.at(millis))
    }

    fn meets(&self, host: &str, peer: &Hello, last: u8, millis: u64) -> Option<Version> {
        let now = self.at(millis);
        let there = address(last);
        let wish = self.registry.met_other_protocol(host, peer, there, now);
        if let Some(version) = wish {
            self.registry.wish_is_sent(there, version, now);
        }
        wish
    }

    fn links(&self, host: &str, peer: &Hello, last: u8) -> Member {
        self.registry.greeted(host, &peer.name, address(last));
        let member = self.registry.join(peer, address(last), OpenedBy::Us);
        member.unwrap()
    }

    fn build(&self, host: &str, millis: u64) -> Option<PeerBuild> {
        let machines = self.registry.status(self.at(millis)).machines;
        let row = machines.into_iter().find(|row| row.host == host);
        row.unwrap().build
    }

    fn asked(&self, host: &str, millis: u64) -> Option<(Version, bool)> {
        let asked = self.build(host, millis)?.asked?;
        Some((asked.version, asked.is_overdue))
    }
}

#[test]
fn a_wish_is_taken_for_an_older_machine_that_takes_updates_and_can_hear_it() {
    let refused = Err(WishRefusal::NotReachable);
    for (app, takes_update, linked, other_protocol) in [
        ("0.14.0", true, Ok(()), Ok(())),
        ("0.14.0", false, refused, refused),
        ("0.14.1", true, refused, refused),
        ("0.14.2", true, refused, refused),
        ("unknown", true, refused, refused),
    ] {
        let desk = Desk::new(&["pc"]);
        assert_eq!(desk.want("pc", "0.14.1", 0), refused, "never met");
        assert_eq!(desk.build("pc", 0), None);
        let peer = |protocol| Hello {
            takes_update,
            ..hello(protocol, "pc", app)
        };
        let member = desk.links("pc", &peer(PROTOCOL_VERSION), 1);
        assert_eq!(desk.want("PC", "0.14.1", 0), linked, "{app} {takes_update}");
        assert_eq!(member.outbox().had_wishes(), linked.is_ok());
        assert_eq!(desk.asked("pc", 0).is_some(), linked.is_ok());
        desk.registry.leave(&member, || {});
        assert_eq!(desk.want("pc", "0.14.1", 0), refused, "same protocol, away");

        let desk = Desk::new(&["pc"]);
        desk.meets("pc", &peer(OTHER_PROTOCOL), 1, 0);
        let answer = desk.want("pc", "0.14.1", 0);
        assert_eq!(answer, other_protocol, "{app} {takes_update}");
        let icon = MachineWish::Icon(Default::default());
        let answer = desk.registry.want("pc", icon, desk.start);
        assert_eq!(answer, refused, "only an update can wait");
    }
}

#[test]
fn a_waiting_wish_goes_once_and_only_to_its_machine_though_another_has_its_name() {
    let desk = Desk::new(&["pc", "nas", "tv"]);
    let peer = hello(OTHER_PROTOCOL, "pc", "0.13.5");
    desk.meets("nas", &peer, 2, 0);
    desk.meets("tv", &peer, 3, 0);
    let namesake = desk.links("pc", &hello(PROTOCOL_VERSION, "pc", "0.13.5"), 1);
    assert_eq!(desk.want("nas", "0.14.1", 0), Ok(()));

    assert!(!namesake.outbox().had_wishes());
    assert_eq!(desk.asked("pc", 0), None);
    assert_eq!(desk.asked("tv", 0), None);
    assert_eq!(desk.meets("tv", &peer, 3, 1), None);
    assert_eq!(desk.meets("nas", &peer, 2, 1), Some(v("0.14.1")));
    assert_eq!(desk.meets("nas", &peer, 2, 2), None, "it is sent once");
}

#[test]
fn a_waiting_wish_goes_over_the_link_when_the_machine_learned_our_protocol_meanwhile() {
    for (app, is_sent) in [("0.14.0", true), ("0.14.1", false)] {
        let desk = Desk::new(&["pc"]);
        desk.meets("pc", &hello(OTHER_PROTOCOL, "pc", "0.13.5"), 1, 0);
        assert_eq!(desk.want("pc", "0.14.1", 0), Ok(()));
        for is_sent in [is_sent, false] {
            let member = desk.links("pc", &hello(PROTOCOL_VERSION, "pc", app), 1);
            assert_eq!(member.outbox().had_wishes(), is_sent, "{app}");
            desk.registry.leave(&member, || {});
        }
    }
}

#[test]
fn a_wish_belongs_to_the_machine_behind_the_address() {
    let waits = Some((v("0.14.1"), false));
    for (what, name, app, takes_update, is_sent, asked) in [
        ("the same", "pc", "0.13.5", true, true, waits),
        ("renamed", "office", "0.13.5", true, true, waits),
        ("updated by hand", "PC", "0.14.0", true, true, waits),
        ("another one", "nas", "0.14.0", true, false, None),
        ("another older one", "nas", "0.13.0", true, false, None),
        ("another newer one", "nas", "0.15.0", true, false, None),
        ("another of no build", "nas", "", true, false, None),
        ("takes none now", "office", "0.13.5", false, false, waits),
        ("has it already", "pc", "0.14.1", true, false, None),
        ("has a newer one", "pc", "0.15.0", true, false, None),
    ] {
        let desk = Desk::new(&["pc"]);
        desk.meets("pc", &hello(OTHER_PROTOCOL, "pc", "0.13.5"), 1, 0);
        assert_eq!(desk.want("pc", "0.14.1", 0), Ok(()));
        let next = Hello {
            takes_update,
            ..hello(OTHER_PROTOCOL, name, app)
        };
        let sent = desk.meets("pc", &next, 1, 1);
        assert_eq!(sent.is_some(), is_sent, "{what}");
        assert_eq!(desk.asked("pc", 1), asked, "{what}");
    }
}

#[test]
fn a_machine_at_another_address_is_a_new_record_and_the_old_one_is_forgotten() {
    let desk = Desk::new(&["pc", "nas"]);
    let peer = hello(OTHER_PROTOCOL, "pc", "0.13.5");
    desk.meets("pc", &peer, 1, 0);
    assert_eq!(desk.want("pc", "0.14.1", 0), Ok(()));
    assert_eq!(desk.meets("pc", &peer, 2, 1), None);
    assert_eq!(desk.asked("pc", 1), None);
    assert_eq!(desk.meets("nas", &peer, 1, 2), None, "the freed address");

    assert_eq!(desk.want("pc", "0.14.1", 3), Ok(()));
    desk.links("pc", &hello(PROTOCOL_VERSION, "pc", "0.13.5"), 3);
    assert_eq!(desk.meets("nas", &peer, 2, 4), None, "freed by a link");
}

#[test]
fn a_wish_waits_five_minutes_and_its_answer_is_expected_five_minutes_after_it_is_sent() {
    let peer = hello(OTHER_PROTOCOL, "pc", "0.13.5");
    let asked = |is_overdue| Some((v("0.14.1"), is_overdue));
    let just_in_time = FIVE_MINUTES - 1;
    for (met, is_sent) in [(just_in_time, true), (FIVE_MINUTES, false)] {
        let desk = Desk::new(&["pc"]);
        desk.meets("pc", &peer, 1, 0);
        assert_eq!(desk.want("pc", "0.14.1", 0), Ok(()));
        assert_eq!(desk.asked("pc", just_in_time), asked(false));
        assert_eq!(desk.asked("pc", FIVE_MINUTES), asked(true));
        assert_eq!(desk.meets("pc", &peer, 1, met).is_some(), is_sent);
        assert_eq!(desk.asked("pc", FIVE_MINUTES), asked(!is_sent));
        assert_eq!(desk.asked("pc", met + FIVE_MINUTES), asked(true));
        assert_eq!(desk.meets("pc", &peer, 1, met + FIVE_MINUTES), None);
        assert_eq!(desk.want("pc", "0.14.1", met + FIVE_MINUTES), Ok(()));
        assert_eq!(desk.asked("pc", met + FIVE_MINUTES), asked(false));
    }
}

#[test]
fn a_wish_that_could_not_be_written_waits_on_but_not_longer() {
    let desk = Desk::new(&["pc"]);
    let peer = hello(OTHER_PROTOCOL, "pc", "0.13.5");
    desk.meets("pc", &peer, 1, 0);
    assert_eq!(desk.want("pc", "0.14.1", 0), Ok(()));
    let tries = |millis| {
        let now = desk.at(millis);
        let wish = desk
            .registry
            .met_other_protocol("pc", &peer, address(1), now);
        if let Some(version) = wish {
            desk.registry.wish_is_not_sent(address(1), version);
        }
        wish
    };
    for (millis, expected) in [
        (200_000, Some(v("0.14.1"))),
        (299_999, Some(v("0.14.1"))),
        (300_000, None),
    ] {
        assert_eq!(tries(millis), expected, "{millis}");
    }
}

#[test]
fn an_asked_machine_keeps_its_row_through_a_restart_until_it_comes_with_that_version() {
    let desk = Desk::new(&["pc"]);
    let member = desk.links("pc", &hello(PROTOCOL_VERSION, "pc", "0.14.0"), 1);
    assert_eq!(desk.want("pc", "0.14.1", 0), Ok(()));
    let installing = told("0.14.1", UpdateStep::Installing);
    desk.registry.update_told(&member, installing);
    desk.registry.leave(&member, || {});
    let away = desk.build("pc", FIVE_MINUTES - 1).unwrap();
    assert_eq!(away.progress, installing);
    assert_eq!(desk.asked("pc", 1), Some((v("0.14.1"), false)));
    assert_eq!(desk.asked("pc", FIVE_MINUTES), Some((v("0.14.1"), true)));

    for (name, app, asked) in [
        ("office", "0.14.0", Some((v("0.14.1"), false))),
        ("office", "0.14.1", None),
    ] {
        desk.links("pc", &hello(PROTOCOL_VERSION, name, app), 1);
        assert_eq!(desk.asked("pc", 1), asked, "{name} {app}");
        assert_eq!(desk.build("pc", 1).unwrap().version, v(app));
    }
}

#[test]
fn a_failure_told_before_the_wish_does_not_answer_it() {
    let failing = Hello {
        update: failure("0.14.1"),
        ..hello(OTHER_PROTOCOL, "pc", "0.13.5")
    };
    let desk = Desk::new(&["pc"]);
    let progress = || desk.build("pc", 0).unwrap().progress;
    desk.meets("pc", &failing, 1, 0);
    assert_eq!(progress(), failure("0.14.1"));
    assert_eq!(desk.want("pc", "0.14.1", 0), Ok(()));
    assert_eq!(progress(), None, "told before the click");
    desk.meets("pc", &failing, 1, 0);
    assert_eq!(progress(), None, "told before the wish arrived");
    desk.meets("pc", &failing, 1, 0);
    assert_eq!(progress(), failure("0.14.1"), "the answer");

    let desk = Desk::new(&["pc"]);
    let same_protocol = Hello {
        version: PROTOCOL_VERSION,
        ..failing
    };
    let member = desk.links("pc", &same_protocol, 1);
    assert_eq!(desk.want("pc", "0.14.1", 0), Ok(()));
    assert_eq!(desk.build("pc", 0).unwrap().progress, None);
    desk.registry.update_told(&member, failure("0.14.1"));
    let answered = desk.build("pc", 0).unwrap().progress;
    assert_eq!(answered, failure("0.14.1"));
}

#[test]
fn a_wish_heard_at_a_parting_is_told_only_until_the_stop() {
    let desk = Desk::new(&["pc"]);
    let mut told = 0;
    assert!(desk.registry.start());
    desk.registry.while_running(|| told += 1);
    assert_eq!(told, 1);
    desk.registry.stop();
    desk.registry.while_running(|| told += 1);
    assert_eq!(told, 1);
}
