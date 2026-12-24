use std::net::{IpAddr, Ipv4Addr};

use super::{OpenedBy, Registry};
use crate::{Hello, HubSettings, LinkStatus, PROTOCOL_VERSION};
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
    }
}

fn mac_with(hosts: &[&str]) -> Registry {
    Registry::for_machines(&HubSettings {
        name: "mac".to_string(),
        icon: MachineIcon::Laptop,
        port: 1,
        connect: hosts.iter().map(|host| host.to_string()).collect(),
        accept: Vec::new(),
    })
}

fn icon_of(registry: &Registry, host: &str) -> Option<(MachineIcon, bool)> {
    let machines = registry.status().machines;
    let machine = machines.into_iter().find(|machine| machine.host == host);
    match machine?.link {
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
        registry.want_icon("pc", MachineIcon::Cloud);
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
    registry.want_icon("tv", MachineIcon::Cloud);
    assert_eq!(icon_of(&registry, "tv"), None);
    assert_eq!(icon_of(&registry, "pc"), Some((peer.icon, true)));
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
