use std::fmt;
use std::io::{self, BufRead, BufReader, ErrorKind, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use serde::de::Error as _;

use magic_island_domain::period::UsagePeriod;
use magic_island_island::MachineLimits;
use magic_island_island::usage::UsageParts;
use magic_island_log::log_line;
use magic_island_protocol::{MachineWish, ViewSettings};
use magic_island_settings::{MachineIcon, SharedNews};
use magic_island_update::{UpdateProgress, Version};

use crate::registry::key_of;
use crate::{Hello, MAX_LINE_BYTES, MachineState, Message, MessageError, Outbox, PROTOCOL_VERSION};

const LONGEST_LINE_BREAK: &str = "\r\n";
const WRITER_THREAD: &str = "sync-writer";
const SHUTDOWN_CHECK: Duration = Duration::from_secs(1);
const LAST_WORDS: Duration = Duration::from_secs(2);
const RETRY_PAUSE: Duration = Duration::from_millis(10);

#[derive(Clone, Copy, Debug)]
pub struct LinkTimings {
    pub greeting: Duration,
    pub ping: Duration,
    pub silence: Duration,
}

impl Default for LinkTimings {
    fn default() -> LinkTimings {
        LinkTimings {
            greeting: Duration::from_secs(5),
            ping: Duration::from_secs(5),
            silence: Duration::from_secs(15),
        }
    }
}

pub struct Meeting {
    reader: BufReader<TcpStream>,
    writer: Arc<TcpStream>,
    peer: Hello,
    own: Hello,
    timings: LinkTimings,
}

pub struct Link(Meeting);

pub(crate) struct Parting {
    pub is_wish_sent: bool,
    pub wanted: Option<Version>,
}

pub enum Received {
    View(Box<ViewSettings>),
    Shared(Box<SharedNews>),
    Wanted(MachineWish),
    UpdateState(Option<UpdateProgress>),
    UsageWanted(UsagePeriod),
    Limits(Vec<MachineLimits>),
    State(Box<MachineState>),
    Usage(Box<UsageParts>),
}

#[derive(Debug)]
pub enum LinkEnd {
    Closed,
    Stopped,
    Silent,
    OtherVersion(u32),
    SameName,
    Unexpected,
    Message(MessageError),
    Io(io::Error),
}

impl fmt::Display for LinkEnd {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LinkEnd::Closed => write!(f, "the other machine closed the connection"),
            LinkEnd::Stopped => write!(f, "stopped by this machine"),
            LinkEnd::Silent => write!(f, "the other machine does not respond"),
            LinkEnd::OtherVersion(version) if *version < PROTOCOL_VERSION => {
                write!(f, "the other machine has an older Magic Island, update it")
            }
            LinkEnd::OtherVersion(_) => write!(
                f,
                "the other machine has a newer Magic Island, update this one"
            ),
            LinkEnd::SameName => write!(f, "both machines have the same name"),
            LinkEnd::Unexpected => write!(f, "message out of order"),
            LinkEnd::Message(error) => write!(f, "{error}"),
            LinkEnd::Io(error) => match error.raw_os_error() {
                Some(code) => write!(f, "connection failed: {}, code {code}", error.kind()),
                None => write!(f, "connection failed: {}", error.kind()),
            },
        }
    }
}

impl From<io::Error> for LinkEnd {
    fn from(error: io::Error) -> LinkEnd {
        match error.kind() {
            ErrorKind::TimedOut => LinkEnd::Silent,
            ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted | ErrorKind::BrokenPipe => {
                LinkEnd::Closed
            }
            kind if macos_refuses_options_of_a_closed_socket(kind) => LinkEnd::Closed,
            _ => LinkEnd::Io(error),
        }
    }
}

fn macos_refuses_options_of_a_closed_socket(kind: ErrorKind) -> bool {
    cfg!(target_os = "macos") && kind == ErrorKind::InvalidInput
}

impl Meeting {
    pub fn greet(stream: TcpStream, own: Hello, timings: LinkTimings) -> Result<Meeting, LinkEnd> {
        let deadline = Instant::now() + timings.greeting;
        stream.set_nodelay(true)?;
        let own_hello = Message::Hello(own.clone());
        let own_line = own_hello.to_line().map_err(LinkEnd::Message)?;
        write_until(deadline, &stream, &own_line)?;

        let mut reader = BufReader::new(stream.try_clone()?);
        let first = read_message(&mut reader, || deadline)?;
        let Message::Hello(peer) = first else {
            return Err(LinkEnd::Unexpected);
        };
        Ok(Meeting {
            reader,
            writer: Arc::new(stream),
            peer,
            own,
            timings,
        })
    }

    pub(crate) fn peer(&self) -> &Hello {
        &self.peer
    }

    pub(crate) fn speaks_other_protocol(&self) -> bool {
        self.peer.version != PROTOCOL_VERSION
    }

    pub(crate) fn part(&mut self, wish: Option<Version>) -> Parting {
        let deadline = Instant::now() + LAST_WORDS;
        let is_wish_sent = wish.is_some_and(|version| {
            let line = Message::UpdateWanted(Some(version)).to_line();
            line.is_ok_and(|line| write_until(deadline, &self.writer, &line).is_ok())
        });
        let _ = self.writer.shutdown(Shutdown::Write);
        let wanted = match read_message(&mut self.reader, || deadline) {
            Ok(Message::UpdateWanted(version)) => version,
            _ => None,
        };
        Parting {
            is_wish_sent,
            wanted,
        }
    }

    pub fn into_link(self) -> Result<Link, LinkEnd> {
        if self.speaks_other_protocol() {
            return Err(LinkEnd::OtherVersion(self.peer.version));
        }
        if key_of(&self.peer.name) == key_of(&self.own.name) {
            return Err(LinkEnd::SameName);
        }
        Ok(Link(self))
    }
}

impl Link {
    pub fn peer(&self) -> &str {
        &self.0.peer.name
    }

    pub(crate) fn peer_hello(&self) -> &Hello {
        &self.0.peer
    }

    pub(crate) fn own_hello(&self) -> &Hello {
        &self.0.own
    }

    pub fn peer_icon(&self) -> MachineIcon {
        self.0.peer.icon
    }

    pub fn talk(self, outbox: &Outbox, received: impl FnMut(Received)) -> LinkEnd {
        let Meeting {
            reader,
            writer,
            timings,
            ..
        } = self.0;
        if !outbox.connect(Arc::clone(&writer)) {
            return LinkEnd::Stopped;
        }
        thread::scope(|scope| {
            let writing = thread::Builder::new()
                .name(WRITER_THREAD.to_string())
                .spawn_scoped(scope, || {
                    if let Err(end) = send_all(&writer, outbox, timings) {
                        outbox.disconnect(end);
                    }
                });
            let end = match writing {
                Ok(_) => receive_all(reader, timings.silence, received),
                Err(error) => LinkEnd::Io(error),
            };
            outbox.disconnect(end);
        });
        outbox.take_end().unwrap_or(LinkEnd::Stopped)
    }
}

fn receive_all(
    mut reader: BufReader<TcpStream>,
    silence: Duration,
    mut received: impl FnMut(Received),
) -> LinkEnd {
    loop {
        match read_message(&mut reader, || Instant::now() + silence) {
            Ok(Message::View(view)) => received(Received::View(view)),
            Ok(Message::Shared(news)) => received(Received::Shared(news)),
            Ok(Message::IconWanted(Some(icon))) => {
                received(Received::Wanted(MachineWish::Icon(icon)));
            }
            Ok(Message::NameWanted(Some(name))) => {
                received(Received::Wanted(MachineWish::Name(name)));
            }
            Ok(Message::UpdateWanted(Some(version))) => {
                received(Received::Wanted(MachineWish::Update(version)));
            }
            Ok(Message::UpdateState(progress)) => received(Received::UpdateState(progress)),
            Ok(Message::UsageWanted(period)) => received(Received::UsageWanted(period)),
            Ok(Message::Limits(limits)) => received(Received::Limits(limits)),
            Ok(Message::State(state)) => received(Received::State(state)),
            Ok(Message::Usage(usage)) => received(Received::Usage(usage)),
            Ok(
                Message::IconWanted(None)
                | Message::NameWanted(None)
                | Message::UpdateWanted(None)
                | Message::Ping,
            ) => {}
            Ok(Message::Hello(_)) => return LinkEnd::Unexpected,
            Err(end) => return end,
        }
    }
}

fn send_all(stream: &TcpStream, outbox: &Outbox, timings: LinkTimings) -> Result<(), LinkEnd> {
    let mut ping_at = Instant::now() + timings.ping;
    while let Some(message) = outbox.next(ping_at) {
        match message.to_line() {
            Ok(line) => {
                write_until(Instant::now() + timings.silence, stream, &line)?;
                ping_at = Instant::now() + timings.ping;
            }
            Err(error) => log_line!("sync: message is not sent: {error}"),
        }
    }
    Ok(())
}

fn read_message(
    reader: &mut BufReader<TcpStream>,
    deadline: impl Fn() -> Instant,
) -> Result<Message, LinkEnd> {
    let mut line = Vec::new();
    while !line.ends_with(b"\n") {
        wait_for_bytes(reader, deadline())?;
        let arrived = reader.buffer();
        if arrived.is_empty() {
            return Err(LinkEnd::Closed);
        }
        let line_break = arrived.iter().position(|byte| *byte == b'\n');
        let taken = line_break.map_or(arrived.len(), |index| index + 1);
        if line.len() + taken > MAX_LINE_BYTES + LONGEST_LINE_BREAK.len() {
            return Err(LinkEnd::Message(MessageError::TooLong));
        }
        line.extend_from_slice(&arrived[..taken]);
        reader.consume(taken);
    }
    String::from_utf8(line)
        .map_err(|_| MessageError::Unreadable(serde_json::Error::custom("not UTF-8")))
        .and_then(|line| Message::from_line(&line))
        .map_err(LinkEnd::Message)
}

fn wait_for_bytes(reader: &mut BufReader<TcpStream>, deadline: Instant) -> io::Result<()> {
    loop {
        let timeout = time_left(deadline)?.min(SHUTDOWN_CHECK);
        reader.get_ref().set_read_timeout(Some(timeout))?;
        match reader.fill_buf() {
            Err(error) if is_temporary(&error) => thread::sleep(RETRY_PAUSE),
            outcome => return outcome.map(|_| ()),
        }
    }
}

fn write_until(deadline: Instant, mut stream: &TcpStream, line: &str) -> io::Result<()> {
    let mut unsent = line.as_bytes();
    stream.set_nonblocking(true)?;
    while !unsent.is_empty() {
        time_left(deadline)?;
        match stream.write(unsent) {
            Ok(sent) => unsent = &unsent[sent..],
            Err(error) if is_temporary(&error) => thread::sleep(RETRY_PAUSE),
            Err(error) => return Err(error),
        }
    }
    stream.set_nonblocking(false)
}

fn is_temporary(error: &io::Error) -> bool {
    use ErrorKind::{Interrupted, TimedOut, WouldBlock};
    matches!(error.kind(), Interrupted | TimedOut | WouldBlock)
}

fn time_left(deadline: Instant) -> io::Result<Duration> {
    match deadline.saturating_duration_since(Instant::now()) {
        Duration::ZERO => Err(ErrorKind::TimedOut.into()),
        left => Ok(left),
    }
}
