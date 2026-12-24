use std::io;
use std::net::{IpAddr, Shutdown, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::thread;

use magic_island_sync::Network;

use super::{POLL, PORT, local_listener};

pub struct Relay {
    pub address: SocketAddr,
    pub opened: AtomicUsize,
    pub open: AtomicUsize,
    target: Mutex<Option<SocketAddr>>,
}

impl Relay {
    pub fn start() -> Arc<Relay> {
        let listener = local_listener();
        let relay = Arc::new(Relay {
            address: listener.local_addr().unwrap(),
            opened: AtomicUsize::new(0),
            open: AtomicUsize::new(0),
            target: Mutex::new(None),
        });
        let accepting = Arc::clone(&relay);
        thread::spawn(move || {
            for near in listener.incoming() {
                let target = *accepting.target.lock().unwrap();
                if let Some(Ok(far)) = target.map(TcpStream::connect) {
                    accepting.join(near.unwrap(), far);
                }
            }
        });
        relay
    }

    pub fn counts(&self) -> (usize, usize) {
        (self.opened.load(SeqCst), self.open.load(SeqCst))
    }

    fn join(self: &Arc<Relay>, near: TcpStream, far: TcpStream) {
        self.opened.fetch_add(1, SeqCst);
        self.open.fetch_add(1, SeqCst);
        let closed = Arc::new(AtomicBool::new(false));
        for (from, to) in [(&near, &far), (&far, &near)] {
            let (relay, closed) = (Arc::clone(self), Arc::clone(&closed));
            let (mut from, mut to) = (from.try_clone().unwrap(), to.try_clone().unwrap());
            to.set_nodelay(true).unwrap();
            thread::spawn(move || {
                let _ = io::copy(&mut from, &mut to);
                if !closed.swap(true, SeqCst) {
                    relay.open.fetch_sub(1, SeqCst);
                }
                let _ = from.shutdown(Shutdown::Both);
                let _ = to.shutdown(Shutdown::Both);
            });
        }
    }
}

#[derive(Default)]
pub struct TestNetwork {
    pub hosts: Vec<(&'static str, SocketAddr)>,
    pub own: Option<Arc<Relay>>,
    pub port_address: Option<SocketAddr>,
    pub without_address: usize,
    pub refuses: bool,
    pub slow_checks: usize,
    pub slow_checks_end: AtomicBool,
    pub checks: AtomicUsize,
    pub listens: AtomicUsize,
    pub lookups: AtomicUsize,
    pub hosts_are_lost: AtomicBool,
    pub lookup_is_slow: AtomicBool,
}

impl Network for TestNetwork {
    fn listen_on(&self, port: u16) -> Option<SocketAddr> {
        assert_eq!(port, PORT);
        if self.listens.fetch_add(1, SeqCst) < self.without_address {
            return None;
        }
        let free = self
            .port_address
            .unwrap_or_else(|| local_listener().local_addr().unwrap());
        *self.own.as_ref()?.target.lock().unwrap() = Some(free);
        Some(free)
    }

    fn addresses_of(&self, host: &str, port: u16) -> Vec<SocketAddr> {
        assert_eq!(port, PORT);
        self.lookups.fetch_add(1, SeqCst);
        while self.lookup_is_slow.load(SeqCst) {
            thread::sleep(POLL);
        }
        if self.hosts_are_lost.load(SeqCst) {
            return Vec::new();
        }
        let known = self.hosts.iter().filter(|(name, _)| *name == host);
        known.map(|(_, address)| *address).collect()
    }

    fn accepted_host(&self, _from: IpAddr, accept: &[String]) -> Option<String> {
        assert!(!accept.is_empty());
        if self.checks.fetch_add(1, SeqCst) < self.slow_checks {
            while !self.slow_checks_end.load(SeqCst) {
                thread::sleep(POLL);
            }
        }
        accept.first().filter(|_| !self.refuses).cloned()
    }
}
