use std::io::{Read, Write};
use std::sync::Arc;
use std::sync::atomic::Ordering::SeqCst;
use std::time::Duration;

use magic_island_domain::period::Period;

use super::support::*;

const HELLO: &[u8] = b"{\"hello\":{\"version\":1,\"name\":\"stranger\"}}\n";

fn bytes_before_the_end(mut stream: std::net::TcpStream) -> usize {
    let mut bytes = [0; 64];
    stream.read(&mut bytes).unwrap_or_else(|error| {
        assert_eq!(error.kind(), std::io::ErrorKind::ConnectionReset);
        0
    })
}

#[test]
fn a_machine_that_is_not_accepted_gets_no_byte_and_one_log_line() {
    let log = LogFile::open();
    let mut setup = Setup::new("mac").listens().view(Period::Days7);
    setup.network.refuses = true;
    let island = setup.start();

    for sends_hello in [false, true, true] {
        let mut stream = island.connection();
        if sends_hello {
            let _ = stream.write_all(HELLO);
        }
        assert_eq!(bytes_before_the_end(stream), 0);
    }

    assert_eq!(island.events.all(), []);
    assert_eq!(log.lines_with("sync: refused 127.0.0.1: not in accept"), 1);
}

#[test]
fn a_connection_beyond_sixteen_is_closed_until_one_ends() {
    let island = Setup::new("mac").listens().start();
    let mut open: Vec<_> = (0..16).map(|_| island.connection()).collect();
    for stream in &mut open {
        assert_eq!(stream.read(&mut [0; 1]).unwrap(), 1);
    }

    assert_eq!(bytes_before_the_end(island.connection()), 0);

    open.pop();
    eventually("a free place", || {
        bytes_before_the_end(island.connection()) > 0
    });
}

#[test]
fn the_listener_waits_for_an_address() {
    let mut setup = Setup::new("mac").listens();
    setup.network.without_address = 2;
    let island = setup.start();
    Peer::greet(island.connection(), "pc");
    assert!(island.network.listens.load(SeqCst) >= 3);
}

#[test]
fn nothing_runs_when_no_machine_is_listed() {
    let island = Setup::new("mac").start();
    assert_eq!(Arc::strong_count(&island.network), 1);
    assert_eq!(Arc::strong_count(&island.events), 1);
}

#[test]
fn a_machine_of_another_version_is_dialled_after_the_long_pause_and_logged_once() {
    let log = LogFile::open();
    for (host, refused, dialled_again) in [
        ("rare-old-pc", Duration::from_secs(60), false),
        ("often-old-pc", Duration::from_millis(20), true),
    ] {
        let (pc, address) = peer_host();
        let mut setup = Setup::new("mac").dials(host, address);
        setup.timings.refused = refused;
        let island = setup.start();
        let answer = || {
            let mut stream = dialled(&pc);
            let hello = b"{\"hello\":{\"version\":99,\"name\":\"pc\"}}\n";
            stream.write_all(hello).unwrap();
            let _ = stream.read_to_end(&mut Vec::new());
        };
        answer();
        if dialled_again {
            answer();
            answer();
        } else {
            assert_stays(|| island.lookups());
        }
        let line = format!("sync: cannot connect to {host}: other protocol version: 99");
        eventually("the log line", || log.lines_with(&line) > 0);
        assert_eq!(log.lines_with(&line), 1);
        assert_eq!(island.events.all(), []);
    }
}
