use std::net::SocketAddr;

use super::Tailnet;
use crate::Network;
use crate::tailnet::in_tailnet;

#[test]
fn only_tailnet_addresses_are_dialled() {
    for (host, dialled) in [
        ("127.0.0.1", None),
        ("192.168.0.5", None),
        ("8.8.8.8", None),
        ("fd7a:115c:a1e0::1", None),
        ("100.64.0.1", Some("100.64.0.1:1")),
    ] {
        let expected: Vec<SocketAddr> = dialled
            .map(|text| text.parse().unwrap())
            .into_iter()
            .collect();
        assert_eq!(Tailnet.addresses_of(host, 1), expected, "{host}");
    }
}

#[test]
fn only_listed_tailnet_machines_are_accepted() {
    for (from, accept, accepted) in [
        (
            "100.64.0.1",
            vec!["100.64.0.2", "100.64.0.1"],
            Some("100.64.0.1"),
        ),
        ("100.64.0.3", vec!["100.64.0.2", "100.64.0.1"], None),
        ("192.168.0.5", vec!["192.168.0.5"], None),
        ("127.0.0.1", vec!["127.0.0.1"], None),
    ] {
        let accept: Vec<String> = accept.into_iter().map(str::to_string).collect();
        assert_eq!(
            Tailnet.accepted_host(from.parse().unwrap(), &accept),
            accepted.map(str::to_string),
            "{from}"
        );
    }
}

#[test]
fn the_listener_takes_only_a_tailnet_address_with_the_asked_port() {
    if let Some(address) = Tailnet.listen_on(1234) {
        assert!(in_tailnet(address.ip()).is_some(), "{address}");
        assert_eq!(address.port(), 1234);
    }
}
