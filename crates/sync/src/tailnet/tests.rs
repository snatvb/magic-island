use std::cell::RefCell;
use std::net::IpAddr;

use super::{accepted_host, host_addresses, in_tailnet};

fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

fn hosts(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

fn addresses_in_the_test_tailnet(host: &str) -> Vec<IpAddr> {
    match host {
        "pc" => vec![ip("100.64.0.1")],
        "mac" => vec![ip("fd7a:115c:a1e0::2"), ip("100.64.0.2")],
        "mac-alias" => vec![ip("100.64.0.2")],
        "unknown" => Vec::new(),
        text => vec![ip(text)],
    }
}

fn accepted_and_resolved(from: &str, accept: &[&str]) -> (Option<String>, Vec<String>) {
    let resolved = RefCell::new(Vec::new());
    let accept = hosts(accept);
    let accepted = accepted_host(ip(from), &accept, |host| {
        resolved.borrow_mut().push(host.to_string());
        addresses_in_the_test_tailnet(host)
    })
    .map(str::to_string);
    (accepted, resolved.into_inner())
}

#[test]
fn only_the_tailscale_ipv4_range_is_the_tailnet() {
    for (address, inside) in [
        ("100.63.255.255", false),
        ("100.64.0.0", true),
        ("100.127.255.255", true),
        ("100.128.0.0", false),
        ("10.0.0.1", false),
        ("127.0.0.1", false),
        ("::1", false),
        ("fd7a:115c:a1e0::1", false),
        ("::ffff:100.64.0.1", false),
    ] {
        let expected = inside.then(|| address.parse().unwrap());
        assert_eq!(in_tailnet(ip(address)), expected, "{address}");
    }
}

#[test]
fn a_listed_machine_is_accepted_by_any_of_its_addresses() {
    for (from, accept, host, resolved) in [
        ("100.64.0.2", vec!["pc", "mac"], "mac", vec!["pc", "mac"]),
        (
            "100.64.0.2",
            vec!["unknown", "mac"],
            "mac",
            vec!["unknown", "mac"],
        ),
        ("100.64.0.2", vec!["mac", "mac-alias"], "mac", vec!["mac"]),
    ] {
        assert_eq!(
            accepted_and_resolved(from, &accept),
            (Some(host.to_string()), hosts(&resolved)),
            "{from} of {accept:?}"
        );
    }
}

#[test]
fn an_unlisted_tailnet_machine_is_refused() {
    assert_eq!(accepted_and_resolved("100.64.0.9", &["pc", "mac"]).0, None);
    assert_eq!(accepted_and_resolved("100.64.0.9", &[]), (None, Vec::new()));
}

#[test]
fn an_address_outside_the_tailnet_is_refused_unresolved_even_when_listed() {
    for from in ["192.168.0.5", "fd7a:115c:a1e0::2", "::ffff:100.64.0.1"] {
        assert_eq!(
            accepted_and_resolved(from, &[from, "mac"]),
            (None, Vec::new()),
            "{from}"
        );
    }
}

#[test]
fn an_address_written_as_text_is_its_own_host() {
    for address in ["100.64.0.1", "fd7a:115c:a1e0::1"] {
        assert_eq!(host_addresses(address), [ip(address)]);
    }
}

#[test]
fn a_host_the_resolver_fails_on_has_no_addresses() {
    let name_no_resolver_takes = "mac\0";
    assert!(host_addresses(name_no_resolver_takes).is_empty());
}

#[test]
fn an_empty_host_is_not_this_machine() {
    assert!(host_addresses("").is_empty());
}
