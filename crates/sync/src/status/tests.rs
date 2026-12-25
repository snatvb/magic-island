use std::net::{IpAddr, Ipv4Addr};

use super::{Hosts, LinkStatus};
use crate::{Hub, HubSettings, HubStatus, own_version};
use magic_island_protocol::{ListenerStatus, MachineStatus};

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

#[test]
fn every_listed_machine_waits_once_in_settings_order_before_the_start() {
    for (connect, accept, hosts, listener) in [
        (
            vec!["Mac"],
            vec!["mac", "nas"],
            vec!["Mac", "nas"],
            ListenerStatus::Waiting,
        ),
        (
            vec!["tv", "Mac", "TV"],
            vec![],
            vec!["tv", "Mac"],
            ListenerStatus::Off,
        ),
        (vec![], vec!["nas"], vec!["nas"], ListenerStatus::Waiting),
    ] {
        let hub = Hub::new(HubSettings {
            name: "pc".to_string(),
            icon: Default::default(),
            port: 1,
            connect: names(&connect),
            accept: names(&accept),
            version: own_version(),
            takes_update: false,
        });
        let machines = hosts.into_iter().map(|host| MachineStatus {
            host: host.to_string(),
            link: LinkStatus::Waiting,
            build: None,
        });
        let expected = HubStatus {
            machines: machines.collect(),
            listener,
        };
        assert_eq!(hub.status(), expected);
    }
}

#[test]
fn a_former_name_is_kept_until_it_is_told_once() {
    let (here, elsewhere) = (1, 2);
    for (what, greetings, former) in [
        ("the first name", vec![("mini", here)], None),
        (
            "the same name",
            vec![("mini", here), ("mini", here)],
            Some(None),
        ),
        (
            "a new name",
            vec![("mini", here), ("office", here)],
            Some(Some("mini")),
        ),
        (
            "the link ended before it was told",
            vec![("mini", here), ("office", here), ("office", here)],
            Some(Some("mini")),
        ),
        (
            "renamed twice",
            vec![("mini", here), ("office", here), ("study", here)],
            Some(Some("mini")),
        ),
        (
            "and back",
            vec![("mini", here), ("office", here), ("mini", here)],
            Some(None),
        ),
        (
            "another machine",
            vec![("mini", here), ("office", elsewhere)],
            Some(None),
        ),
    ] {
        let mut hosts = Hosts::listed(&names(&["pc"]), &[]);
        for (name, last) in &greetings {
            let address = Ipv4Addr::new(100, 64, 0, *last).into();
            hosts.greeted("pc", name.to_string(), address);
        }
        let (now, _) = greetings[greetings.len() - 1];
        let told = hosts.take_former_name(now);
        assert_eq!(told.as_deref(), former.flatten(), "{what}");
        assert_eq!(hosts.take_former_name(now), None, "{what}, told already");
    }
}

#[test]
fn a_former_name_is_told_only_of_its_own_machine_by_any_of_its_entries() {
    let mut hosts = Hosts::listed(&names(&["tv", "pc", "pc-alias"]), &[]);
    let (tv, pc) = (
        IpAddr::from(Ipv4Addr::new(100, 64, 0, 1)),
        IpAddr::from(Ipv4Addr::new(100, 64, 0, 2)),
    );
    for (tv_name, pc_name) in [("tv", "pc"), ("tele", "office")] {
        hosts.greeted("tv", tv_name.to_string(), tv);
        hosts.greeted("pc", pc_name.to_string(), pc);
        hosts.greeted("pc-alias", pc_name.to_string(), pc);
    }
    assert_eq!(hosts.take_former_name("office").as_deref(), Some("pc"));
    assert_eq!(hosts.take_former_name("office"), None);
    assert_eq!(hosts.take_former_name("tele").as_deref(), Some("tv"));
}

#[test]
fn a_link_clears_the_failure_of_every_entry_of_that_machine() {
    let mut hosts = Hosts::listed(&names(&["pc", "pc-alias", "tv"]), &[]);
    let address = IpAddr::from(Ipv4Addr::new(100, 64, 0, 1));
    hosts.greeted("pc", "office".to_string(), address);
    hosts.greeted("pc-alias", "office".to_string(), address);
    for host in ["pc", "pc-alias", "tv"] {
        hosts.failed(host, "asleep".to_string());
    }
    hosts.linked("office");
    let failed: Vec<bool> = hosts
        .iter()
        .map(|host| host.status_without_link() != LinkStatus::Waiting)
        .collect();
    assert_eq!(failed, [false, false, true]);
}
