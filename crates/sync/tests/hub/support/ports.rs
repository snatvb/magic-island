use std::net::{IpAddr, Ipv4Addr, TcpListener, UdpSocket};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

const FIRST_PORT_NO_SYSTEM_GIVES_OUT: u16 = 20_000;
const PORTS: usize = 10_000;
const PORTS_PER_PROCESS: usize = 100;

static TRIED: AtomicUsize = AtomicUsize::new(0);
static OWNED_UNTIL_THE_PROCESS_ENDS: Mutex<Vec<UdpSocket>> = Mutex::new(Vec::new());

pub fn local_listener() -> TcpListener {
    listener_on(Ipv4Addr::LOCALHOST)
}

pub fn listener_on(host: impl Into<IpAddr>) -> TcpListener {
    let host = host.into();
    (0..PORTS)
        .find_map(|_| listener_on_own_port(host, next_port()))
        .expect("a port no other test owns")
}

fn next_port() -> u16 {
    let first = std::process::id() as usize * PORTS_PER_PROCESS;
    let index = (first + TRIED.fetch_add(1, SeqCst)) % PORTS;
    FIRST_PORT_NO_SYSTEM_GIVES_OUT + index as u16
}

fn listener_on_own_port(host: IpAddr, port: u16) -> Option<TcpListener> {
    let owner = UdpSocket::bind((Ipv4Addr::LOCALHOST, port)).ok()?;
    let listener = TcpListener::bind((host, port)).ok()?;
    OWNED_UNTIL_THE_PROCESS_ENDS.lock().unwrap().push(owner);
    Some(listener)
}
