use std::io;
use std::net::{IpAddr, Ipv4Addr, ToSocketAddrs, UdpSocket};

#[cfg(test)]
mod tests;

const ANY_LOCAL_PORT: (Ipv4Addr, u16) = (Ipv4Addr::UNSPECIFIED, 0);
const TAILSCALE_SERVICE: (Ipv4Addr, u16) = (Ipv4Addr::new(100, 100, 100, 100), 53);
const TAILNET: Ipv4Addr = Ipv4Addr::new(100, 64, 0, 0);
const TAILNET_MASK: Ipv4Addr = Ipv4Addr::new(255, 192, 0, 0);

pub fn tailnet_address() -> Option<Ipv4Addr> {
    in_tailnet(address_routed_to_tailscale().ok()?)
}

pub fn host_addresses(host: &str) -> Vec<IpAddr> {
    if host.is_empty() {
        return Vec::new();
    }
    (host, 0)
        .to_socket_addrs()
        .map(|found| found.map(|address| address.ip()).collect())
        .unwrap_or_default()
}

pub fn accepted_host(
    from: IpAddr,
    accept: &[String],
    addresses_of: impl Fn(&str) -> Vec<IpAddr>,
) -> Option<&str> {
    in_tailnet(from)?;
    accept
        .iter()
        .map(String::as_str)
        .find(|host| addresses_of(host).contains(&from))
}

fn address_routed_to_tailscale() -> io::Result<IpAddr> {
    let socket = UdpSocket::bind(ANY_LOCAL_PORT)?;
    socket.connect(TAILSCALE_SERVICE)?;
    Ok(socket.local_addr()?.ip())
}

pub(crate) fn in_tailnet(address: IpAddr) -> Option<Ipv4Addr> {
    match address {
        IpAddr::V4(address) if address & TAILNET_MASK == TAILNET => Some(address),
        IpAddr::V4(_) | IpAddr::V6(_) => None,
    }
}
