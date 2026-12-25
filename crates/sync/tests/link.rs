use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use magic_island_domain::period::Period;
use magic_island_protocol::ViewSettings;
use magic_island_sync::{
    Link, LinkEnd, LinkTimings, MAX_LINE_BYTES, MachineState, Message, Outbox, Received,
};

const PATIENCE: Duration = Duration::from_secs(20);
const PROMPTLY: Duration = Duration::from_secs(5);
const PEER_HELLO: &str = "{\"hello\":{\"version\":3,\"name\":\"pc\"}}\n";
const CALM: LinkTimings = LinkTimings {
    greeting: Duration::from_secs(60),
    ping: Duration::from_secs(60),
    silence: Duration::from_secs(60),
};

struct Talk {
    outbox: Arc<Outbox>,
    received: Receiver<Received>,
    end: Receiver<LinkEnd>,
}

impl Talk {
    fn start(link: Link) -> Talk {
        Talk::with(Arc::default(), link)
    }

    fn with(outbox: Arc<Outbox>, link: Link) -> Talk {
        let (deliver, received) = mpsc::channel();
        let end = in_background({
            let outbox = Arc::clone(&outbox);
            move || link.talk(&outbox, |message| drop(deliver.send(message)))
        });
        Talk {
            outbox,
            received,
            end,
        }
    }

    fn assert_ends(&self, expected: &str) {
        assert_end(&within(PROMPTLY, &self.end), expected);
    }

    fn assert_lives(&self) {
        let end = self.end.try_recv();
        assert!(matches!(end, Err(mpsc::TryRecvError::Empty)), "{end:?}");
    }

    fn received(&self) -> Message {
        match within(PATIENCE, &self.received) {
            Received::View(view) => Message::View(view),
            Received::State(state) => Message::State(state),
            _ => panic!("neither a view nor a state"),
        }
    }
}

fn in_background<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || sender.send(work()));
    receiver
}

fn within<T>(limit: Duration, receiver: &Receiver<T>) -> T {
    let received = receiver.recv_timeout(limit);
    received.unwrap_or_else(|error| panic!("nothing in {limit:?}: {error}"))
}

fn connection() -> (TcpStream, TcpStream) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let ours = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (peer, _) = listener.accept().unwrap();
    peer.set_read_timeout(Some(PATIENCE)).unwrap();
    peer.set_write_timeout(Some(PATIENCE)).unwrap();
    (ours, peer)
}

type Greeting = Receiver<Result<Link, LinkEnd>>;

fn greeting(stream: TcpStream, name: &'static str, timings: LinkTimings) -> Greeting {
    in_background(move || Link::greet(stream, name, Default::default(), timings))
}

fn assert_end(end: &LinkEnd, expected: &str) {
    assert!(
        format!("{end:?}").starts_with(expected),
        "{expected}: {end}"
    );
}

fn greeted(result: &Greeting) -> Link {
    within(PATIENCE, result).unwrap_or_else(|end| panic!("not greeted: {end}"))
}

fn refused(result: &Greeting) -> LinkEnd {
    match within(PROMPTLY, result) {
        Ok(link) => panic!("greeted {}", link.peer()),
        Err(end) => end,
    }
}

fn greeting_answered_with(bytes: &[u8]) -> LinkEnd {
    let (ours, mut peer) = connection();
    let greeting = greeting(ours, "mac", CALM);
    let _ = peer.write_all(bytes);
    refused(&greeting)
}

fn two_links(timings: LinkTimings) -> (Link, Link) {
    let (mac, pc) = connection();
    let mac = greeting(mac, "mac", timings);
    let pc = greeting(pc, "pc", timings);
    (greeted(&mac), greeted(&pc))
}

fn link_with_peer(timings: LinkTimings) -> (Link, Peer) {
    let (ours, mut stream) = connection();
    stream.write_all(PEER_HELLO.as_bytes()).unwrap();
    let link = greeted(&greeting(ours, "mac", timings));
    let mut peer = Peer {
        reader: BufReader::new(stream.try_clone().unwrap()),
        stream,
    };
    let hello = r#"{"hello":{"version":3,"name":"mac","takes_icon":true,"takes_name":true}}"#;
    assert_eq!(peer.read(), Message::from_line(hello).ok());
    (link, peer)
}

struct Peer {
    reader: BufReader<TcpStream>,
    stream: TcpStream,
}

impl Peer {
    fn read(&mut self) -> Option<Message> {
        let mut line = String::new();
        match self.reader.read_line(&mut line) {
            Ok(0) => None,
            Ok(_) => Some(Message::from_line(&line).unwrap()),
            Err(error) => {
                assert_eq!(error.kind(), ErrorKind::ConnectionReset, "{error}");
                None
            }
        }
    }

    fn write(&mut self, bytes: &[u8]) {
        self.stream.write_all(bytes).unwrap();
    }

    fn keep_pinging(&self) {
        let mut stream = self.stream.try_clone().unwrap();
        thread::spawn(move || {
            while stream.write_all(b"\n").is_ok() {
                thread::sleep(Duration::from_millis(20));
            }
        });
    }
}

fn view_of(period: Period) -> Box<ViewSettings> {
    Box::new(ViewSettings {
        period,
        ..ViewSettings::default()
    })
}

fn state_line(today_usd: usize, model_bytes: usize) -> String {
    let state = Message::State(big_state(today_usd, model_bytes));
    state.to_line().unwrap()
}

fn big_state(today_usd: usize, model_bytes: usize) -> Box<MachineState> {
    let line = format!(
        r#"{{"state":{{"collapsed":{{"idle":{{}}}},"period":"today","today_usd":{today_usd},"week_usd":0}}}}"#
    );
    let Ok(Message::State(state)) = Message::from_line(&line) else {
        panic!("not a state: {line}");
    };
    let mut snapshot = state.into_snapshot();
    snapshot.models_seen = ["x".repeat(model_bytes)].into();
    Box::new(MachineState::of(&snapshot))
}

fn state(today_usd: usize) -> Box<MachineState> {
    big_state(today_usd, 0)
}

fn outbox_with(today_usd: usize, period: Period) -> Arc<Outbox> {
    let outbox = Outbox::default();
    outbox.state(*state(today_usd));
    outbox.view(&view_of(period));
    Arc::new(outbox)
}

#[test]
fn default_timings() {
    let timings = LinkTimings::default();
    let limits = [timings.greeting, timings.ping, timings.silence];
    assert_eq!(limits, [5, 5, 15].map(Duration::from_secs));
}

#[test]
fn two_links_exchange_what_was_put_before_the_talk_view_first() {
    let (mac, pc) = two_links(CALM);
    assert_eq!((mac.peer(), pc.peer()), ("pc", "mac"));

    let mac = Talk::with(outbox_with(1, Period::Days7), mac);
    let pc = Talk::with(outbox_with(2, Period::Today), pc);

    assert_eq!(pc.received(), Message::View(view_of(Period::Days7)));
    assert_eq!(pc.received(), Message::State(state(1)));
    assert_eq!(mac.received(), Message::View(view_of(Period::Today)));
    assert_eq!(mac.received(), Message::State(state(2)));

    mac.outbox.state(*state(3));
    assert_eq!(pc.received(), Message::State(state(3)));

    mac.outbox.close();
    mac.assert_ends("Stopped");
    pc.assert_ends("Closed");
}

#[test]
fn small_messages_are_not_delayed() {
    let (ours, mut peer) = connection();
    let same_socket = ours.try_clone().unwrap();
    same_socket.set_nodelay(false).unwrap();
    peer.write_all(PEER_HELLO.as_bytes()).unwrap();
    greeted(&greeting(ours, "mac", CALM));
    assert!(same_socket.nodelay().unwrap());
}

#[test]
fn a_greeting_that_is_not_a_fitting_hello_is_refused() {
    let first_state = state_line(1, 0);
    let cases: [(&[u8], &str); 9] = [
        (
            b"{\"hello\":{\"version\":99,\"name\":\"pc\"}}\n",
            "OtherVersion(99)",
        ),
        (
            b"{\"hello\":{\"version\":3,\"name\":\"Mac\"}}\n",
            "SameName",
        ),
        (first_state.as_bytes(), "Unexpected"),
        (b"\n", "Unexpected"),
        (b"\r\n", "Unexpected"),
        (b"{\"dance\":{}}\n", "Message(Unreadable("),
        (
            b"{\"hello\":{\"version\":3,\"name\":\"pc\xff\"}}\n",
            "Message(Unreadable(",
        ),
        (&[b'x'; 300 * 1024], "Message(TooLong)"),
        (&[b' '; 300 * 1024], "Message(TooLong)"),
    ];
    for (bytes, expected) in cases {
        assert_end(&greeting_answered_with(bytes), expected);
    }
}

#[test]
fn a_greeting_is_limited_as_a_whole() {
    let timings = LinkTimings {
        greeting: Duration::from_millis(100),
        ..CALM
    };
    for drips in [false, true] {
        let (ours, peer) = connection();
        let mut dripping = peer.try_clone().unwrap();
        let started = Instant::now();
        let result = greeting(ours, "mac", timings);
        if drips {
            thread::spawn(move || {
                while dripping.write_all(b" ").is_ok() {
                    thread::sleep(Duration::from_millis(10));
                }
            });
        }
        assert_end(&refused(&result), "Silent");
        assert!(started.elapsed() >= Duration::from_millis(90));
    }
}

#[test]
fn a_peer_that_goes_away_closes_the_link() {
    let (ours, peer) = connection();
    let result = greeting(ours, "mac", CALM);
    drop(peer);
    assert_end(&refused(&result), "Closed");

    let (link, peer) = link_with_peer(CALM);
    let talk = Talk::start(link);
    drop(peer);
    talk.assert_ends("Closed");
}

#[test]
fn a_bad_line_ends_the_talk() {
    let cases: [(&[u8], &str); 4] = [
        (&[b'x'; 300 * 1024], "Message(TooLong)"),
        (b"{\"dance\":{}}\n", "Message(Unreadable("),
        (b"\xff\xfe\n", "Message(Unreadable("),
        (PEER_HELLO.as_bytes(), "Unexpected"),
    ];
    for (bytes, expected) in cases {
        let (link, mut peer) = link_with_peer(CALM);
        let talk = Talk::start(link);
        let _ = peer.stream.write_all(bytes);
        talk.assert_ends(expected);
    }
}

#[test]
fn lines_are_read_however_they_arrive() {
    let (link, mut peer) = link_with_peer(CALM);
    let talk = Talk::start(link);

    peer.write((state_line(1, 0) + &state_line(2, 0)).as_bytes());
    assert_eq!(talk.received(), Message::State(big_state(1, 0)));
    assert_eq!(talk.received(), Message::State(big_state(2, 0)));

    peer.stream.set_nodelay(true).unwrap();
    for byte in state_line(3, 0).bytes() {
        peer.write(&[byte]);
    }
    assert_eq!(talk.received(), Message::State(big_state(3, 0)));

    let longest_model = MAX_LINE_BYTES - state_line(4, 0).trim_end().len();
    let longest_line = state_line(4, longest_model).replace('\n', "\r\n");
    peer.write(longest_line.as_bytes());
    assert_eq!(talk.received(), Message::State(big_state(4, longest_model)));
}

#[test]
fn lines_sent_together_with_the_hello_are_read() {
    let (ours, mut peer) = connection();
    write!(peer, "{PEER_HELLO}{}", state_line(1, 0)).unwrap();
    let link = greeted(&greeting(ours, "mac", CALM));
    assert_eq!(Talk::start(link).received(), Message::State(state(1)));
}

#[test]
fn a_slow_peer_gets_only_the_newest_state() {
    const STATES: usize = 1000;
    const BYTES: usize = 200 * 1024;
    let (link, mut peer) = link_with_peer(CALM);
    let talk = Talk::start(link);
    for number in 1..=STATES {
        talk.outbox.state(*big_state(number, BYTES));
    }

    let last = Message::State(big_state(STATES, BYTES));
    let mut arrived = 1;
    while peer.read().expect("the link ended") != last {
        arrived += 1;
    }
    assert!(arrived < STATES / 2, "{arrived} states arrived");
}

#[test]
fn an_idle_link_lives_on_pings() {
    let timings = LinkTimings {
        ping: Duration::from_millis(50),
        silence: Duration::from_secs(2),
        ..CALM
    };
    let (mac, pc) = two_links(timings);
    let (mac, pc) = (Talk::start(mac), Talk::start(pc));

    thread::sleep(timings.silence + Duration::from_millis(500));

    for talk in [&mac, &pc] {
        talk.assert_lives();
        assert!(talk.received.try_recv().is_err());
    }
}

#[test]
fn a_ping_goes_out_only_after_the_ping_interval() {
    let ping = Duration::from_millis(100);
    let (link, mut peer) = link_with_peer(LinkTimings { ping, ..CALM });
    let started = Instant::now();
    let _talk = Talk::start(link);
    for pings in 1..=3 {
        assert_eq!(peer.read(), Some(Message::Ping));
        assert!(started.elapsed() >= ping * pings);
    }
}

#[test]
fn a_silent_peer_ends_the_talk() {
    let silence = Duration::from_millis(200);
    let (link, _peer) = link_with_peer(LinkTimings { silence, ..CALM });
    let started = Instant::now();
    let talk = Talk::start(link);
    talk.assert_ends("Silent");
    assert!(started.elapsed() >= Duration::from_millis(190));
}

#[test]
fn a_peer_that_does_not_read_ends_the_talk() {
    let silence = Duration::from_secs(1);
    let (link, peer) = link_with_peer(LinkTimings { silence, ..CALM });
    peer.keep_pinging();
    let talk = Talk::start(link);
    let deadline = Instant::now() + PATIENCE;
    let end = loop {
        talk.outbox.state(*big_state(1, 200 * 1024));
        match talk.end.recv_timeout(Duration::from_millis(5)) {
            Ok(end) => break end,
            Err(_) => assert!(Instant::now() < deadline, "the link still lives"),
        }
    };
    assert!(matches!(end, LinkEnd::Silent | LinkEnd::Io(_)), "{end}");
}

#[test]
fn close_ends_an_idle_talk() {
    let (link, mut peer) = link_with_peer(CALM);
    let talk = Talk::start(link);
    talk.outbox.state(*state(1));
    assert_eq!(peer.read(), Some(Message::State(state(1))));

    talk.outbox.close();
    talk.outbox.close();
    talk.outbox.state(*state(2));

    talk.assert_ends("Stopped");
    assert_eq!(peer.read(), None);
}

#[test]
fn close_ends_a_talk_stuck_in_writing() {
    let (link, _peer) = link_with_peer(CALM);
    let talk = Talk::start(link);
    for number in 0..200 {
        talk.outbox.state(*big_state(number, 200 * 1024));
        thread::sleep(Duration::from_millis(2));
    }
    talk.assert_lives();

    talk.outbox.close();

    talk.assert_ends("Stopped");
}

#[test]
fn close_before_the_talk_ends_it_at_once_and_sends_nothing() {
    let (link, mut peer) = link_with_peer(CALM);
    let outbox = outbox_with(1, Period::Today);
    outbox.close();
    outbox.view(&view_of(Period::Days7));

    let talk = Talk::with(outbox, link);

    talk.assert_ends("Stopped");
    assert_eq!(peer.read(), None);
}

#[test]
fn a_state_too_long_to_send_is_skipped() {
    let ping = Duration::from_millis(100);
    let (link, mut peer) = link_with_peer(LinkTimings { ping, ..CALM });
    let talk = Talk::start(link);
    let too_long = big_state(1, MAX_LINE_BYTES);
    let reading = thread::spawn(move || (peer.read(), peer));
    while !reading.is_finished() {
        talk.outbox.state(*too_long.clone());
        thread::sleep(Duration::from_millis(10));
    }
    let (first, mut peer) = reading.join().unwrap();
    talk.outbox.state(*state(2));
    assert_eq!(first, Some(Message::Ping));
    let next = std::iter::from_fn(|| peer.read()).find(|message| *message != Message::Ping);
    assert_eq!(next, Some(Message::State(state(2))));
    talk.assert_lives();
}

#[test]
fn the_text_of_an_end_never_quotes_the_peer() {
    for line in [
        r#"{"hello":{"version":"Secret","name":"pc"}}"#,
        r#"{"Secret":{}}"#,
    ] {
        let end = greeting_answered_with(format!("{line}\n").as_bytes());
        assert!(format!("{end:?}").contains("Secret"), "{end:?}");
        assert!(!end.to_string().contains("Secret"), "{end}");
    }
    let io = LinkEnd::Io(std::io::Error::other("Secret"));
    assert_eq!(io.to_string(), "connection failed: other error");
}
