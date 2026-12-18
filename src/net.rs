use std::cell::Cell;
use std::fmt;
use std::io;
use std::mem;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, SocketAddrV6};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::buffer::{Buffer, unended};
use crate::builtins::{natural, truth};
use crate::calls::{Socket, Working, elapsed, resolve, uptime};
use crate::encodings::{bytes, text, vector};
use crate::error::Fault;
use crate::grants::Reach;
use crate::layout::{Counted, Heap, Kind, Lent, Maybe, RefMut};
use crate::made::{Made, made};
use crate::numbers::whole;
use crate::printer::culprit;
use crate::readers::Reader;
use crate::sleep::{clock, duration, origin};
use crate::table::Table;
use crate::value::{Symbol, Symbols, Value};
use crate::writing::data_of;

pub(crate) mod websocket;

use websocket::Websocket;

const TICK: Duration = Duration::from_millis(100);
const POLL: Duration = Duration::from_millis(10);
const CHUNK: usize = 65_536;
const LINE: usize = 8_192;
const HEAD: usize = 65_536;
const DATAGRAM: usize = 65_536;
const RECORD: usize = 5;
const LONGEST: usize = 16_384 + 2_048;
const GOODBYE: Duration = Duration::from_secs(1);

#[derive(Clone, Copy)]
#[repr(u8)]
pub(crate) enum Net {
    Close,
    Connect,
    Listen,
    Accept,
    Read,
    Write,
    Line,
    Udp,
    Send,
    Receive,
    Local,
    Peer,
    Lookup,
    ConnectWithin,
    Started,
    Frame,
    Next,
    Head,
    Within,
    WebsocketUrl,
    WebsocketOpen,
    WebsocketAccepted,
    WebsocketFrame,
    WebsocketWrite,
    WebsocketNext,
    Granted,
    Secure,
    Secured,
    Record,
    Session,
    Opened,
    Sealed,
    Parting,
    Failed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum Holds {
    Socket,
    Listener,
    Udp,
    Websocket,
    Reader,
}

#[repr(C)]
pub struct Handle {
    holds: Holds,
    named: Named,
    within: Cell<Maybe<Span>>,
    framing: Cell<Framing>,
    local: Maybe<Address>,
    peer: Maybe<Address>,
    open: Lent<Maybe<Open>>,
}

#[derive(Clone, Copy)]
#[repr(C)]
struct Span {
    seconds: u64,
    nanos: u32,
}

#[derive(Clone, Copy)]
#[repr(C)]
struct Address {
    ip: [u8; 16],
    port: u16,
    six: bool,
    flow: u32,
    scope: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum Named {
    Nothing,
    Host,
    Label,
}

impl Heap for Handle {
    const KIND: Kind = Kind::Handle;
    const BYTES: bool = true;
    const TEXT: bool = true;
    type Part = ();
}

#[derive(Clone, Copy)]
#[repr(u8)]
enum Framing {
    Close,
    Length(u64),
    Size,
    Chunk(u64),
    Ending,
    Trailers(usize),
}

enum Broken {
    Record,
    Io(io::Error),
    Past(&'static str),
    Fault(Fault),
}

impl From<io::Error> for Broken {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<Fault> for Broken {
    fn from(fault: Fault) -> Self {
        Self::Fault(fault)
    }
}

type Done<T> = Result<T, Broken>;

struct Wait<'a> {
    stop: &'a AtomicBool,
    within: Option<Duration>,
    started: Duration,
}

impl<'a> Wait<'a> {
    fn of(stop: &'a AtomicBool, within: Option<Duration>) -> Self {
        Self { stop, within, started: uptime() }
    }

    fn goodbye() -> Self {
        static UNSTOPPED: AtomicBool = AtomicBool::new(false);
        Self::of(&UNSTOPPED, Some(GOODBYE))
    }

    fn tick(&self) -> Duration {
        let left = self.within.map_or(TICK, |within| within.saturating_sub(elapsed(self.started)));
        left.clamp(Duration::from_millis(1), TICK)
    }

    fn pause(&self) -> Done<()> {
        stopped(self.stop)?;
        match self.within {
            Some(within) if elapsed(self.started) >= within => {
                Err(io::Error::new(io::ErrorKind::TimedOut, "timed out").into())
            }
            _ => Ok(()),
        }
    }
}

#[repr(u8)]
enum Open {
    Socket(Connection),
    Listener(Socket),
    Udp(Socket),
    Websocket(Websocket),
    Reader(Reader),
}

#[repr(C)]
struct Connection {
    stream: Socket,
    kept: Buffer,
    secured: Maybe<Secured>,
}

#[repr(C)]
struct Secured {
    session: Value,
    received: Buffer,
    owed: Buffer,
    stage: Stage,
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum Stage {
    Starting,
    Open,
    Ended,
    Parted,
}

impl Net {
    pub(crate) fn arity(self) -> (usize, Option<usize>) {
        match self {
            Self::Close
            | Self::Accept
            | Self::Local
            | Self::Peer
            | Self::Lookup
            | Self::Secure
            | Self::Secured
            | Self::Session
            | Self::WebsocketUrl => (1, Some(1)),
            Self::Started => (0, Some(0)),
            Self::Send | Self::Sealed => (4, Some(4)),
            Self::Opened => (5, Some(5)),
            Self::ConnectWithin
            | Self::Frame
            | Self::Next
            | Self::Read
            | Self::Write
            | Self::Line
            | Self::Parting
            | Self::Failed
            | Self::WebsocketWrite => (3, Some(3)),
            _ => (2, Some(2)),
        }
    }
}

impl From<Duration> for Span {
    fn from(span: Duration) -> Self {
        Self { seconds: span.as_secs(), nanos: span.subsec_nanos() }
    }
}

impl From<Span> for Duration {
    fn from(span: Span) -> Self {
        Self::new(span.seconds, span.nanos)
    }
}

impl From<SocketAddr> for Address {
    fn from(address: SocketAddr) -> Self {
        match address {
            SocketAddr::V4(address) => {
                let mut ip = [0; 16];
                ip[..4].copy_from_slice(&address.ip().octets());
                Self { ip, port: address.port(), six: false, flow: 0, scope: 0 }
            }
            SocketAddr::V6(address) => {
                let (ip, port, flow, scope) =
                    (address.ip().octets(), address.port(), address.flowinfo(), address.scope_id());
                Self { ip, port, six: true, flow, scope }
            }
        }
    }
}

impl From<Address> for SocketAddr {
    fn from(Address { ip, port, six, flow, scope }: Address) -> Self {
        if six {
            Self::V6(SocketAddrV6::new(Ipv6Addr::from(ip), port, flow, scope))
        } else {
            Self::V4(SocketAddrV4::new(Ipv4Addr::new(ip[0], ip[1], ip[2], ip[3]), port))
        }
    }
}

impl Handle {
    fn made(holds: Holds, local: Option<SocketAddr>, peer: Option<SocketAddr>, open: Open) -> Self {
        let (within, framing) = (Cell::new(Maybe::Nothing), Cell::new(Framing::Close));
        let [local, peer] = [local, peer].map(|address| address.map(Address::from).into());
        let (named, open) = (Named::Nothing, Lent::new(Maybe::Just(open)));
        Self { holds, named, within, framing, local, peer, open }
    }

    pub(crate) fn reader(label: &str, reader: Reader) -> Value {
        Self::made(Holds::Reader, None, None, Open::Reader(reader)).named(Named::Label, label)
    }

    fn limit(&self, within: Duration) -> io::Result<()> {
        self.within.set(Maybe::Just(within.into()));
        if let Maybe::Just(Open::Socket(connection)) = &*self.open.borrow() {
            connection.limit(within)?;
        }
        Ok(())
    }

    fn addresses(&self) -> [Option<SocketAddr>; 2] {
        [self.local, self.peer].map(|address| address.get().copied().map(SocketAddr::from))
    }

    fn value(self) -> Value {
        self.named(Named::Nothing, "")
    }

    fn named(self, named: Named, name: &str) -> Value {
        made(match self.holds {
            Holds::Socket => Made::Socket,
            Holds::Listener => Made::Listener,
            Holds::Udp => Made::Udp,
            Holds::Websocket => Made::Websocket,
            Holds::Reader => Made::Reader,
        });
        Value::Handle(Counted::made(Self { named, ..self }, [], name.as_bytes()))
    }

    pub(crate) fn kind_code(&self) -> u64 {
        match self.holds {
            Holds::Socket => 13,
            Holds::Listener => 14,
            Holds::Udp => 15,
            Holds::Websocket => 26,
            Holds::Reader => 29,
        }
    }

    pub(crate) fn type_name(&self) -> &'static str {
        match self.holds {
            Holds::Socket => "socket",
            Holds::Listener => "listener",
            Holds::Udp => "udp",
            Holds::Websocket => "websocket",
            Holds::Reader => "reader",
        }
    }
}

impl Counted<Handle> {
    fn host(&self) -> Option<&str> {
        (self.named == Named::Host).then(|| Self::spelling(self))
    }
}

impl fmt::Display for Counted<Handle> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let closed = if self.open.try_borrow().is_some_and(|open| open.get().is_none()) { "closed " } else { "" };
        write!(f, "#[{closed}{}", self.type_name())?;
        if self.named == Named::Label {
            write!(f, " {}", Self::spelling(self))?;
        }
        let [local, peer] = self.addresses();
        if let Some(local) = local {
            write!(f, " {local}")?;
        }
        if let Some(peer) = peer {
            write!(f, " to {peer}")?;
        }
        f.write_str("]")
    }
}

pub(crate) fn compute(
    net: Net,
    name: &Symbol,
    arguments: &[Value],
    symbols: &mut Symbols,
    stop: &AtomicBool,
    reach: &Reach,
) -> Result<Value, Fault> {
    match (net, arguments) {
        (Net::Close, [handle]) => close(handle),
        (Net::Connect, [host, port]) => connect(&host_of(host)?, port_of(port)?, &Wait::of(stop, None), reach),
        (Net::ConnectWithin, [host, port, seconds]) => {
            let within = Some(duration(seconds)?);
            connect(&host_of(host)?, port_of(port)?, &Wait::of(stop, within), reach)
        }
        (Net::Started, []) => Ok(Value::Integer(clock())),
        (Net::Frame, [socket, kind, length]) => frame(socket, kind, length),
        (Net::Next, [socket, end, started]) => next(socket, end, started, stop),
        (Net::Head, [socket, started]) => head(socket, started, stop),
        (Net::Within, [socket, seconds]) => within(socket, seconds),
        (Net::Listen, [host, port]) => listen(&host_of(host)?, port_of(port)?, &Wait::of(stop, None), reach),
        (Net::Accept, [listener]) => accept(listener, stop),
        (Net::Read, [socket, count, started]) => read(socket, count, started, stop),
        (Net::Write, [socket, data, started]) => write(socket, Holds::Socket, data, started, stop),
        (Net::Line, [socket, end, started]) => line(socket, end, started, stop),
        (Net::Udp, [host, port]) => udp(&host_of(host)?, port_of(port)?, &Wait::of(stop, None), reach),
        (Net::Send, [udp, data, host, port]) => {
            send(udp, data, (&host_of(host)?, port_of(port)?), stop, reach).map(|()| data.clone())
        }
        (Net::Receive, [udp, count]) => receive(udp, count, symbols, stop),
        (Net::Local, [handle]) => address(held(handle)?.0.addresses()[0], symbols),
        (Net::Peer, [socket]) => address(opened(socket, Some(Holds::Socket))?.0.addresses()[1], symbols),
        (Net::Lookup, [host]) => lookup(&host_of(host)?, &Wait::of(stop, None), reach),
        (Net::Secure, [socket]) => secure(socket),
        (Net::Secured, [socket]) => {
            encrypted(socket, |connection| connection.secured().1.stage = Stage::Open).map(|()| Value::Empty)
        }
        (Net::Record, [handle, started]) => record(handle, started, stop),
        (Net::Session, [handle]) => encrypted(handle, |connection| connection.secured().1.session.clone()),
        (Net::Opened, [handle, session, length, data, owed]) => open_record(handle, session, length, data, owed),
        (Net::Sealed, [handle, session, records, started]) => sealed(handle, session, records, started, stop),
        (Net::Parting, [handle, session, records]) => parting(handle, session, records),
        (Net::Failed, [handle, reads, reason]) => Err(failure(handle, reads, reason)?),
        (Net::WebsocketUrl, [url]) => websocket::url(url),
        (Net::WebsocketOpen, [socket, url]) => websocket::open(socket, url),
        (Net::WebsocketAccepted, [socket, started]) => websocket::accepted(socket, started, stop),
        (Net::WebsocketFrame, [socket, data]) => websocket::frame(socket, data),
        (Net::WebsocketWrite, [socket, frame, started]) => write(socket, Holds::Websocket, frame, started, stop),
        (Net::WebsocketNext, [socket, started]) => websocket::next(socket, started, stop),
        (Net::Granted, [host, port]) => Ok(truth(reach.host(&host_of(host)?, Some(port_of(port)?)).is_ok())),
        _ => Err(Fault::ArgumentCount(culprit(name))),
    }
}

fn host_of(host: &Value) -> Result<String, Fault> {
    match host {
        Value::String(stamp, text) if text.text(*stamp).contains('\0') => Err(Fault::HoldsNul(culprit(host))),
        Value::String(stamp, text) => Ok(text.text(*stamp).to_owned()),
        other => Err(Fault::NotA(culprit(":string"), culprit(other))),
    }
}

fn port_of(port: &Value) -> Result<u16, Fault> {
    u16::try_from(whole(port)?).map_err(|_| Fault::NotAPort(culprit(port)))
}

fn place(host: &str, port: u16) -> String {
    if host.contains(':') { format!("[{host}]:{port}") } else { format!("{host}:{port}") }
}

fn handle_of(value: &Value) -> Result<&Counted<Handle>, Fault> {
    match value {
        Value::Handle(handle) => Ok(handle),
        other => Err(Fault::NotA(culprit(":socket, :listener, :udp or :websocket"), culprit(other))),
    }
}

fn opened(value: &Value, wanted: Option<Holds>) -> Result<(&Counted<Handle>, RefMut<'_, Maybe<Open>>), Fault> {
    let handle = match (value, wanted) {
        (Value::Handle(handle), None) => handle,
        (Value::Handle(handle), Some(wanted)) if handle.holds == wanted => handle,
        (other, Some(Holds::Socket)) => return Err(Fault::NotA(culprit(":socket"), culprit(other))),
        (other, Some(Holds::Listener)) => return Err(Fault::NotA(culprit(":listener"), culprit(other))),
        (other, Some(Holds::Udp)) => return Err(Fault::NotA(culprit(":udp"), culprit(other))),
        (other, Some(Holds::Websocket)) => return Err(Fault::NotA(culprit(":websocket"), culprit(other))),
        (other, Some(Holds::Reader)) => return Err(Fault::NotA(culprit(":reader"), culprit(other))),
        (other, None) => return handle_of(other).map(|_| unreachable!("a handle is opened above")),
    };
    let open = handle.open.borrow_mut();
    if open.get().is_none() && wanted.is_some() {
        return Err(Fault::Closed(culprit(value)));
    }
    Ok((handle, open))
}

fn held(value: &Value) -> Result<(&Counted<Handle>, RefMut<'_, Maybe<Open>>), Fault> {
    opened(value, Some(handle_of(value)?.holds))
}

pub(crate) fn reading<T>(value: &Value, read: impl FnOnce(&mut Reader) -> T) -> Result<Option<T>, Fault> {
    let (_, mut open) = match opened(value, Some(Holds::Reader)) {
        Err(Fault::Closed(_)) => return Ok(None),
        opened => opened?,
    };
    let Maybe::Just(Open::Reader(reader)) = &mut *open else { unreachable!("a reader holds what it reads") };
    Ok(Some(read(reader)))
}

pub(crate) fn close_reader(value: &Value) {
    if let Value::Handle(handle) = value {
        handle.open.borrow_mut().take();
    }
}

fn stopped(stop: &AtomicBool) -> Result<(), Fault> {
    if stop.swap(false, Ordering::Relaxed) { Err(Fault::Stopped) } else { Ok(()) }
}

fn waited<T: Send + 'static>(
    wait: &Wait<'_>,
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> Result<io::Result<T>, Fault> {
    let working = match Working::start(work) {
        Ok(working) => working,
        Err(refused) => return Ok(Err(refused)),
    };
    loop {
        if let Some(done) = working.done(wait.tick()) {
            return Ok(done);
        }
        match wait.pause() {
            Err(Broken::Io(over)) => return Ok(Err(over)),
            Err(Broken::Fault(fault)) => return Err(fault),
            _ => {}
        }
    }
}

fn waiting(error: &io::Error) -> bool {
    matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted)
}

fn failed(what: String) -> impl FnOnce(io::Error) -> Fault {
    move |error| Fault::Network(what, error)
}

fn socket(stream: Socket) -> io::Result<Handle> {
    let (local, peer) = (stream.local(), stream.peer());
    let connection = Connection { stream, kept: Buffer::new(), secured: Maybe::Nothing };
    connection.limit(TICK)?;
    Ok(Handle::made(Holds::Socket, local, peer, Open::Socket(connection)))
}

fn connect(host: &str, port: u16, wait: &Wait<'_>, reach: &Reach) -> Result<Value, Fault> {
    reach.host(host, Some(port)).map_err(failed(format!("cannot connect to {}", place(host, port))))?;
    let target = host.to_owned();
    let deadline = wait.within.and_then(|within| wait.started.checked_add(within));
    let connected = waited(wait, move || joined(&target, port, deadline))?.and_then(socket);
    let connected = connected.map_err(failed(format!("cannot connect to {}", place(host, port))))?;
    if let Some(within) = wait.within {
        connected.limit(within).map_err(failed(format!("cannot connect to {}", place(host, port))))?;
    }
    Ok(connected.named(Named::Host, host))
}

fn joined(host: &str, port: u16, deadline: Option<Duration>) -> io::Result<Socket> {
    first(host, port, |address| {
        let left = deadline.map_or(Duration::MAX, |deadline| deadline.saturating_sub(uptime()));
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        match Socket::connect(address, left) {
            Err(error) if deadline.is_some() && error.kind() == io::ErrorKind::TimedOut => {
                Err(io::ErrorKind::TimedOut.into())
            }
            connected => Ok(connected),
        }
    })
}

fn addresses(host: &str, port: u16) -> io::Result<Vec<SocketAddr>> {
    let mut addresses = match host.parse() {
        Ok(address) => vec![SocketAddr::new(address, port)],
        Err(_) => resolve(host)?,
    };
    for address in &mut addresses {
        address.set_port(port);
    }
    Ok(addresses)
}

fn first(host: &str, port: u16, open: impl Fn(&SocketAddr) -> io::Result<io::Result<Socket>>) -> io::Result<Socket> {
    let mut failed = None;
    for address in addresses(host, port)? {
        match open(&address)? {
            Ok(opened) => return Ok(opened),
            Err(error) => failed = Some(error),
        }
    }
    Err(failed.unwrap_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "could not resolve to any addresses")))
}

fn listen(host: &str, port: u16, wait: &Wait<'_>, reach: &Reach) -> Result<Value, Fault> {
    reach.host(host, Some(port)).map_err(failed(format!("cannot listen on {}", place(host, port))))?;
    let target = host.to_owned();
    let bound = waited(wait, move || first(&target, port, |address| Ok(Socket::listen(address))))?;
    let listener = bound.map_err(failed(format!("cannot listen on {}", place(host, port))))?;
    Ok(Handle::made(Holds::Listener, listener.local(), None, Open::Listener(listener)).value())
}

fn accept(value: &Value, stop: &AtomicBool) -> Result<Value, Fault> {
    let (_, open) = opened(value, Some(Holds::Listener))?;
    let Maybe::Just(Open::Listener(listener)) = &*open else { unreachable!("a listener holds a listener") };
    let cannot = || failed(format!("cannot accept on {}", culprit(value)));
    loop {
        match listener.accept() {
            Err(error) if waiting(&error) => {
                stopped(stop)?;
                listener.asked(POLL).map_err(cannot())?;
            }
            accepted => return accepted.and_then(socket).map(Handle::value).map_err(cannot()),
        }
    }
}

fn count_of(count: &Value) -> Result<usize, Fault> {
    usize::try_from(whole(count)?).ok().filter(|&count| count > 0).ok_or_else(|| Fault::CountBelowOne(culprit(count)))
}

fn filled(stream: &Socket, into: &mut Buffer, most: usize, wait: &Wait<'_>) -> Done<usize> {
    into.fill(most, |room| {
        loop {
            wait.pause()?;
            match stream.read(room) {
                Err(error) if waiting(&error) => {}
                read => return read.map_err(Broken::Io),
            }
        }
    })
}

impl Connection {
    fn limit(&self, within: Duration) -> io::Result<()> {
        let tick = within.clamp(Duration::from_millis(1), TICK);
        self.stream.limit_reads(tick)?;
        self.stream.limit_writes(tick)
    }

    fn more(&mut self, most: usize, wait: &Wait<'_>) -> Done<usize> {
        match self.secured.get() {
            None => filled(&self.stream, &mut self.kept, most, wait),
            Some(secured) if secured.stage == Stage::Ended => Ok(0),
            Some(_) => Err(Broken::Record),
        }
    }

    fn taken(&mut self, most: usize, wait: &Wait<'_>) -> Done<Vec<u8>> {
        if self.kept.is_empty() {
            self.more(most, wait)?;
        }
        Ok(self.kept.take(most.min(self.kept.len())))
    }

    fn through(
        &mut self,
        ends: impl Fn(&[u8]) -> bool,
        most: usize,
        part: &'static str,
        wait: &Wait<'_>,
    ) -> Done<Vec<u8>> {
        loop {
            if let Some(end) = self.kept.line(most, &ends) {
                return Ok(self.kept.take(end));
            }
            if self.kept.len() >= most {
                return Err(Broken::Past(part));
            }
            if self.more(LINE, wait)? == 0 {
                return Ok(self.kept.rest());
            }
        }
    }

    fn line(&mut self, most: usize, part: &'static str, wait: &Wait<'_>) -> Done<Option<(Vec<u8>, usize)>> {
        let line = self.through(|_| true, most, part, wait)?;
        let length = line.len();
        Ok((length > 0).then(|| (unended(line), length)))
    }

    fn head(&mut self, wait: &Wait<'_>) -> Done<Vec<Vec<u8>>> {
        let blank = |before: &[u8]| matches!(before, [] | [b'\r'] | [.., b'\n'] | [.., b'\n', b'\r']);
        let head = self.through(blank, HEAD, "a head", wait)?;
        let lines = head.split_inclusive(|&byte| byte == b'\n').map(|line| unended(line.to_vec()));
        Ok(lines.take_while(|line| !line.is_empty()).collect())
    }

    fn body(&mut self, framing: &Cell<Framing>, wait: &Wait<'_>) -> Done<Option<Vec<u8>>> {
        let early = || Broken::Io(io::Error::new(io::ErrorKind::UnexpectedEof, "the body ended early"));
        loop {
            match framing.get() {
                Framing::Length(0) => return Ok(None),
                Framing::Length(left) | Framing::Chunk(left) => {
                    let read = self.taken(usize::try_from(left).unwrap_or(CHUNK).min(CHUNK), wait)?;
                    if read.is_empty() {
                        return Err(early());
                    }
                    let left = left - read.len() as u64;
                    framing.set(match framing.get() {
                        Framing::Chunk(_) if left == 0 => Framing::Ending,
                        Framing::Chunk(_) => Framing::Chunk(left),
                        _ => Framing::Length(left),
                    });
                    return Ok(Some(read));
                }
                Framing::Close => {
                    let read = self.taken(CHUNK, wait)?;
                    if !read.is_empty() {
                        return Ok(Some(read));
                    }
                    framing.set(Framing::Length(0));
                }
                Framing::Size => {
                    let (line, _) = self.line(HEAD, "a chunk size line", wait)?.ok_or_else(early)?;
                    framing.set(match chunk_size(&line)? {
                        0 => Framing::Trailers(HEAD),
                        size => Framing::Chunk(size),
                    });
                }
                Framing::Ending => {
                    self.line(HEAD, "a line ending a chunk", wait)?.ok_or_else(early)?;
                    framing.set(Framing::Size);
                }
                Framing::Trailers(left) => framing.set(match self.line(left, "trailers", wait)? {
                    Some((trailer, length)) if !trailer.is_empty() => Framing::Trailers(left - length),
                    _ => Framing::Length(0),
                }),
            }
        }
    }

    fn send(&mut self, pieces: &[&[u8]], wait: &Wait<'_>) -> Done<()> {
        if self.secured.get().is_some() {
            return Err(Broken::Record);
        }
        for piece in pieces {
            let mut left = *piece;
            while !left.is_empty() {
                left = &left[sent(&self.stream, left, wait)?..];
            }
        }
        Ok(())
    }

    fn part(&mut self) -> bool {
        let parting =
            self.secured.get_mut().filter(|secured| !matches!(secured.stage, Stage::Starting | Stage::Parted));
        parting.map(|secured| secured.stage = Stage::Parted).is_some()
    }

    fn secured(&mut self) -> (&Socket, &mut Secured) {
        (&self.stream, self.secured.get_mut().expect("an encrypted connection holds its session"))
    }

    fn record(&mut self, wait: &Wait<'_>) -> Done<Option<Vec<u8>>> {
        let (stream, Secured { received, .. }) = self.secured();
        loop {
            if let &[kind, major, _, high, low, ..] = &received[..] {
                let length = usize::from(u16::from_be_bytes([high, low]));
                let whole =
                    if matches!((kind, major), (20..=24, 3)) && length < LONGEST { RECORD + length } else { RECORD };
                if received.len() >= whole {
                    return Ok(Some(received[..whole].to_vec()));
                }
            }
            if filled(stream, received, RECORD + LONGEST, wait)? == 0 {
                return Ok(None);
            }
        }
    }

    fn seal(&mut self, session: &Value, records: &[u8], wait: &Wait<'_>) -> Done<()> {
        let (stream, secured) = self.secured();
        secured.session = session.clone();
        secured.owed.add(records);
        while !secured.owed.is_empty() {
            let wrote = sent(stream, &secured.owed, wait)?;
            secured.owed.pass(wrote);
        }
        Ok(())
    }
}

fn sent(stream: &Socket, bytes: &[u8], wait: &Wait<'_>) -> Done<usize> {
    loop {
        wait.pause()?;
        match stream.write(bytes) {
            Ok(0) => return Err(Broken::Io(io::ErrorKind::WriteZero.into())),
            Err(error) if waiting(&error) => {}
            wrote => return wrote.map_err(Broken::Io),
        }
    }
}

fn chunk_size(line: &[u8]) -> io::Result<u64> {
    let written = String::from_utf8_lossy(line);
    let size = written.split(';').next().unwrap_or("").trim();
    let hexadecimal = !size.is_empty() && size.bytes().all(|byte| byte.is_ascii_hexdigit());
    let size = u64::from_str_radix(size, 16).ok().filter(|_| hexadecimal).ok_or(size);
    size.map_err(|size| io::Error::new(io::ErrorKind::InvalidData, format!("not a chunk size: {size}")))
}

impl Open {
    fn connection(&mut self) -> &mut Connection {
        match self {
            Self::Socket(connection) => connection,
            Self::Websocket(websocket) => &mut websocket.connection,
            Self::Listener(_) | Self::Udp(_) | Self::Reader(_) => unreachable!("only a socket holds a connection"),
        }
    }
}

fn cannot(value: &Value, handle: &Counted<Handle>, open: &Open, reads: bool) -> String {
    let what = match open {
        Open::Socket(Connection { secured: Maybe::Just(Secured { stage: Stage::Starting, .. }), .. }) => {
            return unstarted(handle);
        }
        Open::Websocket(websocket) => match websocket.opening() {
            Some(url) => return format!("cannot open a WebSocket to {url}"),
            None if reads => "cannot receive on",
            None => "cannot send on",
        },
        _ if reads => "cannot read",
        _ => "cannot write",
    };
    format!("{what} {}", culprit(value))
}

fn connected(
    (value, holds, reads): (&Value, Holds, bool),
    started: &Value,
    stop: &AtomicBool,
    work: impl FnOnce(&Counted<Handle>, &mut Open, &Wait<'_>) -> Done<Value>,
) -> Result<Value, Fault> {
    let (handle, mut open) = opened(value, Some(holds))?;
    let started = Duration::from_nanos(u64::try_from(whole(started)?).unwrap_or_default());
    let within = Option::<Span>::from(handle.within.get()).map(Duration::from);
    let wait = Wait { stop, within, started: origin() + started };
    let open = open.get_mut().expect("an open socket");
    let (what, error) = match work(handle, open, &wait) {
        Ok(done) => return Ok(done),
        Err(Broken::Record) => return Ok(value.clone()),
        Err(Broken::Fault(fault)) => return Err(fault),
        Err(Broken::Io(error)) => (cannot(value, handle, open, reads), error),
        Err(Broken::Past(part)) => {
            let what = match open {
                Open::Websocket(_) => cannot(value, handle, open, reads),
                _ if handle.host().is_some() => "not an HTTP response".to_owned(),
                _ => "not an HTTP request".to_owned(),
            };
            (what, io::Error::new(io::ErrorKind::InvalidData, format!("{part} past 65,536 bytes")))
        }
    };
    Err(Fault::Network(what, error))
}

fn received(
    value: &Value,
    started: &Value,
    stop: &AtomicBool,
    read: impl FnOnce(&Counted<Handle>, &mut Connection, &Wait<'_>) -> Done<Value>,
) -> Result<Value, Fault> {
    connected((value, Holds::Socket, true), started, stop, |handle, open, wait| read(handle, open.connection(), wait))
}

fn head(value: &Value, started: &Value, stop: &AtomicBool) -> Result<Value, Fault> {
    received(value, started, stop, |_, connection, wait| {
        let lines = connection.head(wait)?.into_iter().map(text);
        Ok(Value::listed(lines.collect::<Result<Vec<_>, _>>()?))
    })
}

fn read(value: &Value, count: &Value, started: &Value, stop: &AtomicBool) -> Result<Value, Fault> {
    received(value, started, stop, |_, connection, wait| {
        Ok(vector(&connection.taken(count_of(count)?.min(CHUNK), wait)?))
    })
}

fn line(value: &Value, end: &Value, started: &Value, stop: &AtomicBool) -> Result<Value, Fault> {
    received(value, started, stop, |_, connection, wait| match connection.line(usize::MAX, "a line", wait)? {
        None => Ok(end.clone()),
        Some((line, _)) => Ok(text(line)?),
    })
}

fn frame(value: &Value, kind: &Value, length: &Value) -> Result<Value, Fault> {
    let (handle, _) = opened(value, Some(Holds::Socket))?;
    let framing = match kind {
        Value::Keyword(kind) if kind.name() == "length" => Framing::Length(u64::try_from(whole(length)?).unwrap_or(0)),
        Value::Keyword(kind) if kind.name() == "chunked" => Framing::Size,
        _ => Framing::Close,
    };
    handle.framing.set(framing);
    Ok(Value::Empty)
}

fn next(value: &Value, end: &Value, started: &Value, stop: &AtomicBool) -> Result<Value, Fault> {
    received(value, started, stop, |handle, connection, wait| {
        Ok(connection.body(&handle.framing, wait)?.map_or_else(|| end.clone(), |read| vector(&read)))
    })
}

fn within(value: &Value, seconds: &Value) -> Result<Value, Fault> {
    let (handle, open) = opened(value, Some(Holds::Socket))?;
    drop(open);
    let within = duration(seconds)?;
    handle.limit(within).map_err(failed(format!("cannot limit {}", culprit(value))))?;
    Ok(Value::Empty)
}

fn write(value: &Value, holds: Holds, data: &Value, started: &Value, stop: &AtomicBool) -> Result<Value, Fault> {
    connected((value, holds, false), started, stop, |_, open, wait| {
        open.connection().send(&data_of(data)?.pieces(), wait)?;
        Ok(Value::Empty)
    })
}

fn close(value: &Value) -> Result<Value, Fault> {
    let (_, mut open) = opened(value, None)?;
    let goodbye = match &mut *open {
        Maybe::Just(Open::Socket(connection)) => connection.part().then(Vec::new),
        Maybe::Just(Open::Websocket(websocket)) => {
            websocket.connection.part().then(|| websocket.goodbye()).transpose()?
        }
        _ => None,
    };
    let Some(goodbye) = goodbye else {
        open.take();
        return Ok(Value::Empty);
    };
    Ok(Value::listed([vector(&goodbye)]))
}

fn encrypted<T>(value: &Value, work: impl FnOnce(&mut Connection) -> T) -> Result<T, Fault> {
    let (_, mut open) = held(value)?;
    Ok(work(open.get_mut().expect("an open socket").connection()))
}

fn secure(value: &Value) -> Result<Value, Fault> {
    let (handle, mut open) = opened(value, Some(Holds::Socket))?;
    let Some(host) = handle.host() else { return Err(Fault::NotNamed(culprit(value))) };
    let connection = open.get_mut().expect("an open socket").connection();
    if connection.secured.get().is_some() {
        return Err(Fault::Encrypted(culprit(value)));
    }
    if cfg!(not(feature = "tls")) {
        open.take();
        return Err(Fault::Network(unstarted(handle), io::Error::other("this build has no TLS")));
    }
    let received = mem::take(&mut connection.kept);
    let secured = Secured { session: Value::Empty, received, owed: Buffer::new(), stage: Stage::Starting };
    connection.secured = Maybe::Just(secured);
    Ok(match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(address)) => vector(&address.octets()),
        Ok(IpAddr::V6(address)) => vector(&address.octets()),
        Err(_) => Value::string(host),
    })
}

fn unstarted(handle: &Counted<Handle>) -> String {
    let host = handle.host().unwrap_or_default();
    format!("cannot start TLS with {}", place(host, handle.addresses()[1].map_or(0, |peer| peer.port())))
}

fn record(value: &Value, started: &Value, stop: &AtomicBool) -> Result<Value, Fault> {
    let holds = handle_of(value)?.holds;
    connected((value, holds, true), started, stop, |_, open, wait| {
        Ok(open.connection().record(wait)?.map_or(Value::False, |record| vector(&record)))
    })
}

fn open_record(value: &Value, session: &Value, length: &Value, data: &Value, owed: &Value) -> Result<Value, Fault> {
    let (length, owed) = (natural(length)?, bytes(owed)?);
    let data = if let Value::False = data { None } else { Some(bytes(data)?) };
    encrypted(value, |connection| {
        connection.kept.add(data.as_deref().unwrap_or_default());
        let (_, secured) = connection.secured();
        secured.session = session.clone();
        secured.received.pass(length);
        secured.owed.add(&owed);
        if data.is_none() {
            secured.stage = Stage::Ended;
        }
    })?;
    Ok(Value::Empty)
}

fn sealed(value: &Value, session: &Value, records: &Value, started: &Value, stop: &AtomicBool) -> Result<Value, Fault> {
    let records = bytes(records)?;
    let holds = handle_of(value)?.holds;
    connected((value, holds, false), started, stop, |_, open, wait| {
        open.connection().seal(session, &records, wait)?;
        Ok(Value::Empty)
    })
}

fn parting(value: &Value, session: &Value, records: &Value) -> Result<Value, Fault> {
    let records = bytes(records)?;
    encrypted(value, |connection| drop(connection.seal(session, &records, &Wait::goodbye())))?;
    Ok(Value::Empty)
}

fn failure(value: &Value, reads: &Value, reason: &Value) -> Result<Fault, Fault> {
    let (handle, open) = held(value)?;
    let what = cannot(value, handle, open.get().expect("an open socket"), !matches!(reads, Value::False));
    let reason = reason.as_text().expect("a failure's reason is text");
    Ok(Fault::Network(what, io::Error::other(reason.to_owned())))
}

fn udp(host: &str, port: u16, wait: &Wait<'_>, reach: &Reach) -> Result<Value, Fault> {
    reach.host(host, Some(port)).map_err(failed(format!("cannot bind {}", place(host, port))))?;
    let target = host.to_owned();
    let bound = waited(wait, move || {
        let socket = first(&target, port, |address| Ok(Socket::udp(address)))?;
        socket.limit_reads(TICK)?;
        Ok(socket)
    })?;
    let socket = bound.map_err(failed(format!("cannot bind {}", place(host, port))))?;
    Ok(Handle::made(Holds::Udp, socket.local(), None, Open::Udp(socket)).value())
}

fn send(value: &Value, data: &Value, (host, port): (&str, u16), stop: &AtomicBool, reach: &Reach) -> Result<(), Fault> {
    let (handle, open) = opened(value, Some(Holds::Udp))?;
    let data = bytes(data)?;
    let Maybe::Just(Open::Udp(socket)) = &*open else { unreachable!("a udp handle holds a socket") };
    let cannot = || failed(format!("cannot send to {}", place(host, port)));
    reach.host(host, Some(port)).map_err(cannot())?;
    let target = host.to_owned();
    let addresses = waited(&Wait::of(stop, None), move || addresses(&target, port))?.map_err(cannot())?;
    let family = handle.addresses()[0].map(|local| local.is_ipv4());
    let Some(address) = addresses.iter().find(|address| Some(address.is_ipv4()) == family).or(addresses.first()) else {
        return Err(cannot()(io::ErrorKind::NotFound.into()));
    };
    socket.send_to(&data, address).map_err(cannot())
}

fn receive(value: &Value, count: &Value, symbols: &mut Symbols, stop: &AtomicBool) -> Result<Value, Fault> {
    let (_, open) = opened(value, Some(Holds::Udp))?;
    let count = count_of(count)?;
    let Maybe::Just(Open::Udp(socket)) = &*open else { unreachable!("a udp handle holds a socket") };
    let mut packet = vec![0; DATAGRAM];
    loop {
        match socket.receive_from(&mut packet) {
            Ok((read, from)) => {
                packet.truncate(read.min(count));
                let data = (Value::Keyword(symbols.keyword("data")), vector(&packet));
                return table([data].into_iter().chain(parts(from, symbols)));
            }
            Err(error) if waiting(&error) => stopped(stop)?,
            Err(error) => return Err(failed(format!("cannot receive on {}", culprit(value)))(error)),
        }
    }
}

fn parts(address: SocketAddr, symbols: &mut Symbols) -> [(Value, Value); 2] {
    [
        (Value::Keyword(symbols.keyword("host")), Value::string(address.ip().to_string())),
        (Value::Keyword(symbols.keyword("port")), Value::Integer(address.port().into())),
    ]
}

fn address(address: Option<SocketAddr>, symbols: &mut Symbols) -> Result<Value, Fault> {
    let address = address.ok_or_else(|| Fault::Network("no address".to_owned(), io::ErrorKind::NotConnected.into()))?;
    table(parts(address, symbols))
}

fn table(entries: impl IntoIterator<Item = (Value, Value)>) -> Result<Value, Fault> {
    let mut table = Table::sized(3);
    for (key, value) in entries {
        table.insert(key, value)?;
    }
    Ok(Value::table(table))
}

fn lookup(host: &str, wait: &Wait<'_>, reach: &Reach) -> Result<Value, Fault> {
    reach.host(host, None).map_err(failed(format!("cannot look up {host}")))?;
    let target = host.to_owned();
    let found = waited(wait, move || addresses(&target, 0))?;
    let found = found.map_err(failed(format!("cannot look up {host}")))?;
    let mut addresses: Vec<String> = Vec::new();
    for address in found {
        let shown = address.ip().to_string();
        if !addresses.contains(&shown) {
            addresses.push(shown);
        }
    }
    Ok(Value::listed(addresses.into_iter().map(Value::string)))
}

#[cfg(test)]
mod search {
    use std::cell::Cell;
    use std::io;

    use super::{AtomicBool, Fault, TICK, Wait, elapsed, first, uptime, waited};

    #[test]
    fn the_next_address_is_tried_after_a_refusal_and_none_once_the_time_is_over() {
        let tried = Cell::new(0);
        let open = |over: bool| {
            tried.set(0);
            let failed = first("localhost", 1, |_| {
                tried.set(tried.get() + 1);
                let refused = io::Error::from(io::ErrorKind::ConnectionRefused);
                if over { Err(io::ErrorKind::TimedOut.into()) } else { Ok(Err(refused)) }
            });
            (failed.err().map(|error| error.kind()), tried.get())
        };
        assert_eq!(open(true), (Some(io::ErrorKind::TimedOut), 1));
        assert_eq!(open(false).0, Some(io::ErrorKind::ConnectionRefused));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_time_the_system_ends_is_over_for_a_connection_with_a_deadline_alone() {
        let failed = std::thread::spawn(|| {
            crate::calls::refuse(libc::SYS_connect, libc::ETIMEDOUT);
            let deadline = super::uptime() + super::TICK * 100;
            [Some(deadline), None].map(|deadline| {
                let failed = super::joined("127.0.0.1", 1, deadline).err().unwrap();
                (failed.kind(), failed.raw_os_error())
            })
        });
        let timed_out = |code| (io::ErrorKind::TimedOut, code);
        assert_eq!(failed.join().unwrap(), [timed_out(None), timed_out(Some(libc::ETIMEDOUT))]);
    }

    #[test]
    fn a_stop_ends_a_wait_on_work_the_system_has_not_finished() {
        let (stop, started) = (AtomicBool::new(true), uptime());
        let waited = waited(&Wait::of(&stop, None), || {
            crate::calls::sleep(TICK * 30);
            Ok(())
        });
        assert!(matches!(waited, Err(Fault::Stopped)));
        assert!(elapsed(started) < TICK * 10, "{:?}", elapsed(started));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_thread_the_system_refuses_is_an_error_of_the_wait() {
        let refused = std::thread::spawn(|| {
            crate::calls::refuse(libc::SYS_clone3, libc::ENOSYS);
            crate::calls::refuse(libc::SYS_clone, libc::EAGAIN);
            let waited = waited(&Wait::of(&AtomicBool::new(false), None), || Ok(()));
            waited.ok().and_then(Result::err).and_then(|error| error.raw_os_error())
        });
        assert_eq!(refused.join().unwrap(), Some(libc::EAGAIN));
    }
}

#[cfg(all(test, feature = "tls"))]
mod tests {
    use std::io::Read;
    use std::net::{TcpListener, TcpStream};
    use std::thread;

    use super::{
        AtomicBool, Broken, Buffer, Connection, Done, Duration, Maybe, Secured, Socket, Stage, TICK, Value, Wait,
    };

    fn connection(kept: &str) -> (Connection, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let stream = Socket::connect(&listener.local_addr().unwrap(), Duration::MAX).unwrap();
        let (received, owed) = (Buffer::new(), Buffer::new());
        let secured = Maybe::Just(Secured { session: Value::Empty, received, owed, stage: Stage::Open });
        let mut connection = Connection { stream, kept: Buffer::new(), secured };
        connection.kept.add(kept.as_bytes());
        (connection, listener.accept().unwrap().0)
    }

    fn done<T>(connection: &mut Connection, work: impl Fn(&mut Connection, &Wait<'_>) -> Done<T>) -> Option<T> {
        match work(connection, &Wait::of(&AtomicBool::new(false), None)) {
            Ok(done) => Some(done),
            Err(Broken::Record) => None,
            Err(_) => panic!("work breaks off for a record alone"),
        }
    }

    fn line(connection: &mut Connection) -> Option<String> {
        let (line, _) = done(connection, |connection, wait| connection.line(usize::MAX, "a line", wait))??;
        Some(String::from_utf8(line).unwrap())
    }

    #[test]
    fn a_line_broken_off_for_a_record_is_whole_once_read_again_and_a_read_between_takes_its_start() {
        let (mut connection, _) = connection("past");
        assert_eq!(line(&mut connection), None);
        connection.kept.add(b" it\nnext");
        assert_eq!(line(&mut connection).as_deref(), Some("past it"));
        assert_eq!(line(&mut connection), None);
        assert_eq!(done(&mut connection, |connection, wait| connection.taken(3, wait)).unwrap(), b"nex");
        connection.kept.add(b"\n\n");
        assert_eq!(line(&mut connection).as_deref(), Some("t"));
        assert_eq!(line(&mut connection).as_deref(), Some(""));
    }

    #[test]
    fn records_a_slow_reader_takes_in_parts_arrive_whole_and_in_order() {
        let (mut connection, mut peer) = connection("");
        connection.limit(TICK).unwrap();
        let records: Vec<u8> = (0..32_000_000_u32).map(|at| (at / 7).to_le_bytes()[0]).collect();
        let arrived = thread::scope(|scope| {
            let reading = scope.spawn(move || {
                let mut arrived = Vec::new();
                thread::sleep(TICK * 3);
                peer.read_to_end(&mut arrived).unwrap();
                arrived
            });
            done(&mut connection, |connection, wait| connection.seal(&Value::Empty, &records, wait)).unwrap();
            drop(connection);
            reading.join().unwrap()
        });
        assert!(arrived == records, "{} of {}", arrived.len(), records.len());
    }

    #[test]
    fn a_head_broken_off_anywhere_for_a_record_is_whole_once_read_again() {
        for ending in ["\n", "\r\n"] {
            let (mut blank, _) = connection(&format!("{ending}past"));
            assert_eq!(done(&mut blank, Connection::head), Some(Vec::new()));
            assert_eq!(&blank.kept[..], b"past");
            let head = format!("one{ending}two{ending}{ending}");
            for cut in 1..head.len() {
                let (mut connection, _) = connection(&head[..cut]);
                assert_eq!(done(&mut connection, Connection::head), None);
                connection.kept.add(&head.as_bytes()[cut..]);
                connection.kept.add(b"past");
                let lines = done(&mut connection, Connection::head).unwrap();
                assert_eq!(lines, [b"one", b"two"], "{head:?} cut at {cut}");
                assert_eq!(&connection.kept[..], b"past", "{head:?} cut at {cut}");
            }
        }
    }
}
