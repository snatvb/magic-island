use std::net::{IpAddr, Ipv4Addr};

use super::{Hosts, LinkStatus};
use crate::{Hub, HubSettings, HubStatus};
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
        });
        let machines = hosts.into_iter().map(|host| MachineStatus {
            host: host.to_string(),
            link: LinkStatus::Waiting,
        });
        let expected = HubStatus {
            machines: machines.collect(),
            listener,
        };
        assert_eq!(hub.status(), expected);
    }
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
