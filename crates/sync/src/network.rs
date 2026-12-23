use std::net::{IpAddr, SocketAddr};

use crate::tailnet::in_tailnet;
use crate::{Network, accepted_host, host_addresses, tailnet_address};

#[cfg(test)]
mod tests;

pub struct Tailnet;

impl Network for Tailnet {
    fn listen_on(&self, port: u16) -> Option<SocketAddr> {
        tailnet_address().map(|address| (address, port).into())
    }

    fn addresses_of(&self, host: &str, port: u16) -> Vec<SocketAddr> {
        host_addresses(host)
            .into_iter()
            .filter_map(in_tailnet)
            .map(|address| (address, port).into())
            .collect()
    }

    fn accepted_host(&self, from: IpAddr, accept: &[String]) -> Option<String> {
        accepted_host(from, accept, host_addresses).map(str::to_string)
    }
}
