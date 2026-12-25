use std::net::{IpAddr, Ipv4Addr};
use std::time::{Duration, Instant};

use super::{OpenedBy, Registry};
use crate::{Hello, HubSettings, LinkStatus, PROTOCOL_VERSION, own_version};
use magic_island_protocol::{MachineWish, WishRefusal};
use magic_island_settings::MachineIcon;

fn address(last: u8) -> IpAddr {
    Ipv4Addr::new(100, 64, 0, last).into()
}

fn hello(name: &str) -> Hello {
    Hello {
        version: PROTOCOL_VERSION,
        name: name.to_string(),
        icon: Default::default(),
        takes_icon: false,
        takes_name: false,
        ..Hello::default()
    }
}

fn renamable(name: &str) -> Hello {
    Hello {
        takes_name: true,
        ..hello(name)
    }
}

fn want_cloud(registry: &Registry, host: &str) -> Result<(), WishRefusal> {
    registry.want(host, MachineWish::Icon(MachineIcon::Cloud), Instant::now())
}

fn want_name(registry: &Registry, host: &str, name: &str, now: Instant) -> Result<(), WishRefusal> {
    registry.want(host, MachineWish::Name(name.to_string()), now)
}

fn name_and_renaming(registry: &Registry, now: Instant) -> Option<(String, Option<String>)> {
    match link_of(registry, "pc", now)? {
        LinkStatus::Connected {
            name, renaming_to, ..
        } => Some((name, renaming_to)),
        _ => None,
    }
}

fn mac_with(hosts: &[&str]) -> Registry {
    Registry::for_machines(&HubSettings {
        name: "mac".to_string(),
        icon: MachineIcon::Laptop,
        port: 1,
        connect: hosts.iter().map(|host| host.to_string()).collect(),
        accept: Vec::new(),
        version: own_version(),
        takes_update: false,
    })
}

fn link_of(registry: &Registry, host: &str, now: Instant) -> Option<LinkStatus> {
    let machines = registry.status(now).machines;
    let machine = machines.into_iter().find(|machine| machine.host == host);
    machine.map(|machine| machine.link)
}

fn icon_of(registry: &Registry, host: &str) -> Option<(MachineIcon, bool)> {
    match link_of(registry, host, Instant::now())? {
        LinkStatus::Connected {
            icon, takes_icon, ..
        } => Some((icon, takes_icon)),
        _ => None,
    }
}

#[test]
fn a_new_link_to_a_machine_brings_the_icon_and_the_abilities_of_its_present_build() {
    let registry = mac_with(&["pc"]);
    let there = address(1);
    registry.greeted("pc", "pc", there);
    for (icon, takes_icon, after_a_wish) in [
        (MachineIcon::Home, true, MachineIcon::Cloud),
        (MachineIcon::Server, false, MachineIcon::Server),
        (MachineIcon::Gamepad, true, MachineIcon::Cloud),
    ] {
        let peer = Hello {
            icon,
            takes_icon,
            ..hello("pc")
        };
        assert!(registry.join(&peer, there, OpenedBy::Us).is_some());
        assert_eq!(icon_of(&registry, "pc"), Some((icon, takes_icon)));
        assert_eq!(want_cloud(&registry, "pc").is_ok(), takes_icon);
        assert_eq!(icon_of(&registry, "pc"), Some((after_a_wish, takes_icon)));
    }
}

#[test]
fn a_wish_never_goes_to_another_machine_of_the_same_name() {
    let registry = mac_with(&["pc", "tv"]);
    registry.greeted("pc", "pc", address(1));
    registry.greeted("tv", "pc", address(2));
    let peer = Hello {
        takes_icon: true,
        ..hello("pc")
    };
    assert!(registry.join(&peer, address(1), OpenedBy::Us).is_some());
    let refused = want_cloud(&registry, "tv");
    assert_eq!(refused, Err(WishRefusal::NotReachable));
    assert_eq!(icon_of(&registry, "tv"), None);
    assert_eq!(icon_of(&registry, "pc"), Some((peer.icon, true)));
}

#[test]
fn a_name_that_any_other_known_machine_has_is_refused_where_it_is_asked() {
    use WishRefusal::{NotReachable, Taken};
    for (host, name, answer) in [
        ("pc", " MAC ", Err(Taken)),
        ("pc", "Living-Room", Err(Taken)),
        ("pc", " basement", Err(Taken)),
        ("pc", "guest", Err(Taken)),
        ("pc", "nas", Ok(())),
        ("pc", "PC", Ok(())),
        ("pc", "office", Ok(())),
        ("tv", "office", Err(NotReachable)),
        ("nas", "office", Err(NotReachable)),
        ("never-seen", "office", Err(NotReachable)),
        ("nobody", "office", Err(NotReachable)),
    ] {
        let registry = mac_with(&["pc", "tv", "nas", "never-seen"]);
        for (listed, called, last) in [("pc", "pc", 1), ("tv", "living-room", 2)] {
            registry.greeted(listed, called, address(last));
        }
        registry.greeted("nas", "Basement", address(3));
        for (peer, last) in [
            (renamable("pc"), 1),
            (hello("living-room"), 2),
            (hello("guest"), 4),
        ] {
            assert!(registry.join(&peer, address(last), OpenedBy::Us).is_some());
        }
        let now = Instant::now();
        assert_eq!(
            want_name(&registry, host, name, now),
            answer,
            "{host} {name}"
        );
        let shown = answer.is_ok().then(|| name.to_string());
        let expected = Some(("pc".to_string(), shown));
        assert_eq!(name_and_renaming(&registry, now), expected, "{host} {name}");
    }
}

#[test]
fn a_name_is_promised_to_one_machine_until_it_greets_again_or_a_minute_passes() {
    use WishRefusal::Taken;
    let start = Instant::now();
    let at = |millis| start + Duration::from_millis(millis);
    let registry = mac_with(&["pc", "nas"]);
    let greets = |host: &str, name: &str, last: u8| {
        registry.greeted(host, name, address(last));
        let member = registry.join(&renamable(name), address(last), OpenedBy::Us);
        member.unwrap()
    };
    let pc = greets("pc", "pc", 1);
    greets("nas", "nas", 2);
    let ask = |host, name, millis| want_name(&registry, host, name, at(millis));

    assert_eq!(ask("pc", "Office", 0), Ok(()));
    assert_eq!(ask("pc", "office", 1), Ok(()), "its own promise");
    assert_eq!(ask("nas", "OFFICE", 1), Err(Taken));
    registry.leave(&pc, || {});
    assert_eq!(ask("nas", "office", 60_000), Err(Taken), "it is away");
    assert_eq!(ask("nas", "office", 60_001), Ok(()), "it is not coming");

    assert_eq!(ask("nas", "study", 60_002), Ok(()));
    greets("pc", "pc", 1);
    assert_eq!(ask("pc", "study", 60_003), Err(Taken));
    greets("nas", "nas", 2);
    assert_eq!(ask("pc", "study", 60_004), Ok(()), "nas did not take it");
}

#[test]
fn a_machine_listed_twice_gets_back_the_name_its_other_entry_remembers() {
    let registry = mac_with(&["pc", "pc-alias"]);
    registry.greeted("pc-alias", "office", address(1));
    registry.greeted("pc", "pc", address(1));
    let member = registry.join(&renamable("pc"), address(1), OpenedBy::Us);
    assert!(member.is_some());
    let asked = want_name(&registry, "pc", "office", Instant::now());
    assert_eq!(asked, Ok(()));
}

#[test]
fn the_wished_name_is_shown_for_ten_seconds_beside_the_present_one() {
    let registry = mac_with(&["pc"]);
    registry.greeted("pc", "pc", address(1));
    let joins = || {
        let member = registry.join(&renamable("pc"), address(1), OpenedBy::Us);
        assert!(member.is_some());
    };
    let start = Instant::now();
    let at = |millis| start + Duration::from_millis(millis);
    let shown_at = |millis| name_and_renaming(&registry, at(millis));
    let named = |renaming: Option<&str>| Some(("pc".to_string(), renaming.map(str::to_string)));
    let ask = |name, millis| assert_eq!(want_name(&registry, "pc", name, at(millis)), Ok(()));

    joins();
    ask("pc", 0);
    assert_eq!(shown_at(0), named(None), "it has this name");
    ask(" office ", 0);
    assert_eq!(shown_at(0), named(Some("office")));
    assert_eq!(shown_at(9_999), named(Some("office")));
    assert_eq!(shown_at(10_000), named(None));
    assert!(registry.outbox("pc").is_some() && registry.outbox("office").is_none());

    ask("study", 11_000);
    assert_eq!(shown_at(20_999), named(Some("study")));
    ask("pc", 21_000);
    assert_eq!(shown_at(21_000), named(None), "the old name is asked back");

    ask("attic", 22_000);
    joins();
    assert_eq!(shown_at(22_000), named(None), "that link ended");
}

#[test]
fn a_name_shared_by_two_addresses_is_found_once() {
    let registry = Registry::new("mac");
    for (step, (name, last, found)) in [
        ("pc", 1, false),
        ("pc", 1, false),
        ("PC", 2, true),
        ("pc", 1, false),
        ("tv", 3, false),
        ("tv", 4, true),
    ]
    .into_iter()
    .enumerate()
    {
        let member = registry.join(&hello(name), address(last), OpenedBy::Them);
        let found_shared = member.map(|member| member.name_found_shared());
        assert_eq!(found_shared, Some(found), "step {step}");
    }
}
