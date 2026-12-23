use std::net::{IpAddr, Ipv4Addr};

use super::{OpenedBy, Registry};

fn address(last: u8) -> IpAddr {
    Ipv4Addr::new(100, 64, 0, last).into()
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
        let member = registry.join(name, Default::default(), address(last), OpenedBy::Them);
        let found_shared = member.map(|member| member.name_found_shared());
        assert_eq!(found_shared, Some(found), "step {step}");
    }
}
