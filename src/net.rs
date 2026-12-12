use std::cell::{Cell, RefCell, RefMut};
use std::fmt;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
#[cfg(any(target_os = "linux", target_os = "android"))]
use std::os::fd::OwnedFd;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use crate::builtins::truth;
use crate::error::Fault;
use crate::grants::Reach;
use crate::made::{Made, made};
use crate::numbers::whole;
use crate::printer::culprit;
use crate::readers::Reader;
use crate::sleep::duration;
use crate::table::Table;
use crate::value::{Symbol, Symbols, Value};
use crate::vector::{Element, Item, Vector};
use crate::writing::data_of;

pub(crate) mod websocket;

use websocket::Websocket;

const TICK: Duration = Duration::from_millis(100);
const POLL: Duration = Duration::from_millis(10);
const SOON: Duration = Duration::from_micros(50);
const CHUNK: usize = 65_536;
const LINE: usize = 8_192;
const HEAD: usize = 65_536;
const DATAGRAM: usize = 65_536;

#[derive(Clone, Copy)]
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
    Tls,
    ConnectWithin,
    Frame,
    Next,
    Head,
    Chunk,
    Within,
    WebsocketConnect,
    WebsocketSend,
    WebsocketReceive,
    Granted,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Holds {
    Socket,
    Listener,
    Udp,
    Websocket,
    Reader,
}

pub struct Handle {
    holds: Holds,
    host: Option<String>,
    label: Option<String>,
    within: Cell<Option<Duration>>,
    framing: Cell<Framing>,
    local: Option<SocketAddr>,
    peer: Option<SocketAddr>,
    open: RefCell<Option<Open>>,
}

#[derive(Clone, Copy, Default)]
enum Framing {
    #[default]
    Close,
    Length(u64),
    Chunked(u64),
    Ended,
}

struct Wait<'a> {
    stop: &'a AtomicBool,
    within: Option<Duration>,
    started: Instant,
}

impl<'a> Wait<'a> {
    fn of(stop: &'a AtomicBool, within: Option<Duration>) -> Self {
        Self { stop, within, started: Instant::now() }
    }

    fn tick(&self) -> Duration {
        let left = self.within.map_or(TICK, |within| within.saturating_sub(self.started.elapsed()));
        left.clamp(Duration::from_millis(1), TICK)
    }

    fn pause(&self) -> Result<Option<io::Error>, Fault> {
        stopped(self.stop)?;
        let over = self.within.is_some_and(|within| self.started.elapsed() >= within);
        Ok(over.then(|| io::Error::new(io::ErrorKind::TimedOut, "timed out")))
    }
}

enum Open {
    Socket(Stream, Vec<u8>),
    Listener(TcpListener),
    Udp(UdpSocket),
    Websocket(Websocket),
    Reader(Reader),
}

enum Stream {
    Plain(TcpStream),
    #[cfg(feature = "tls")]
    Tls(Box<rustls::StreamOwned<rustls::ClientConnection, TcpStream>>),
}

impl Stream {
    fn tcp(&self) -> &TcpStream {
        match self {
            Self::Plain(stream) => stream,
            #[cfg(feature = "tls")]
            Self::Tls(stream) => &stream.sock,
        }
    }
}

impl Read for Stream {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.read(into),
            #[cfg(feature = "tls")]
            Self::Tls(stream) => {
                let rustls::StreamOwned { conn, sock } = &mut **stream;
                match conn.reader().read(into) {
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                    read => return read,
                }
                stepped(conn, sock)?;
                conn.reader().read(into)
            }
        }
    }
}

#[cfg(feature = "tls")]
fn stepped(connection: &mut rustls::ClientConnection, socket: &mut TcpStream) -> io::Result<usize> {
    while connection.wants_write() {
        connection.write_tls(socket)?;
    }
    let read = connection.read_tls(socket)?;
    connection.process_new_packets().map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    Ok(read)
}

impl Write for Stream {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.write(bytes),
            #[cfg(feature = "tls")]
            Self::Tls(stream) => stream.write(bytes),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Plain(stream) => stream.flush(),
            #[cfg(feature = "tls")]
            Self::Tls(stream) => stream.flush(),
        }
    }
}

impl Net {
    pub(crate) fn arity(self) -> (usize, Option<usize>) {
        match self {
            Self::Close
            | Self::Accept
            | Self::Local
            | Self::Peer
            | Self::Lookup
            | Self::Tls
            | Self::Head
            | Self::WebsocketConnect
            | Self::WebsocketReceive => (1, Some(1)),
            Self::Send => (4, Some(4)),
            Self::ConnectWithin | Self::Frame => (3, Some(3)),
            _ => (2, Some(2)),
        }
    }
}

impl Handle {
    fn made(holds: Holds, local: io::Result<SocketAddr>, peer: io::Result<SocketAddr>, open: Open) -> Self {
        let (local, peer) = (local.ok(), peer.ok());
        let (within, framing) = (Cell::new(None), Cell::new(Framing::Close));
        Self { holds, host: None, label: None, within, framing, local, peer, open: RefCell::new(Some(open)) }
    }

    pub(crate) fn reader(label: String, reader: Reader) -> Value {
        let none = || Err(io::ErrorKind::NotConnected.into());
        let made = Self::made(Holds::Reader, none(), none(), Open::Reader(reader));
        Self { label: Some(label), ..made }.value()
    }

    fn limit(&self, within: Duration) -> io::Result<()> {
        self.within.set(Some(within));
        if let Some(Open::Socket(stream, _)) = &*self.open.borrow() {
            let tick = Some(within.clamp(Duration::from_millis(1), TICK));
            stream.tcp().set_read_timeout(tick)?;
            stream.tcp().set_write_timeout(tick)?;
        }
        Ok(())
    }

    fn value(self) -> Value {
        made(match self.holds {
            Holds::Socket => Made::Socket,
            Holds::Listener => Made::Listener,
            Holds::Udp => Made::Udp,
            Holds::Websocket => Made::Websocket,
            Holds::Reader => Made::Reader,
        });
        Value::Handle(Rc::new(self))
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

impl fmt::Display for Handle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let closed = if self.open.try_borrow().is_ok_and(|open| open.is_none()) { "closed " } else { "" };
        write!(f, "#[{closed}{}", self.type_name())?;
        if let Some(label) = &self.label {
            write!(f, " {label}")?;
        }
        if let Some(local) = self.local {
            write!(f, " {local}")?;
        }
        if let Some(peer) = self.peer {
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
        (Net::Close, [handle]) => {
            opened(handle, None)?.1.take();
            Ok(Value::Empty)
        }
        (Net::Connect, [host, port]) => connect(&host_of(host)?, port_of(port)?, &Wait::of(stop, None), reach),
        (Net::ConnectWithin, [host, port, seconds]) => {
            let within = Some(duration(seconds)?);
            connect(&host_of(host)?, port_of(port)?, &Wait::of(stop, within), reach)
        }
        (Net::Frame, [socket, kind, length]) => frame(socket, kind, length),
        (Net::Next, [socket, end]) => next(socket, end, stop),
        (Net::Head, [socket]) => head(socket, stop),
        (Net::Chunk, [socket, data]) => chunk(socket, data, stop),
        (Net::Within, [socket, seconds]) => within(socket, seconds),
        (Net::Listen, [host, port]) => listen(&host_of(host)?, port_of(port)?, &Wait::of(stop, None), reach),
        (Net::Accept, [listener]) => accept(listener, stop),
        (Net::Read, [socket, count]) => read(socket, count, stop),
        (Net::Write, [socket, data]) => write(socket, data, stop).map(|()| data.clone()),
        (Net::Line, [socket, end]) => line(socket, end, stop),
        (Net::Udp, [host, port]) => udp(&host_of(host)?, port_of(port)?, &Wait::of(stop, None), reach),
        (Net::Send, [udp, data, host, port]) => {
            send(udp, data, (&host_of(host)?, port_of(port)?), stop, reach).map(|()| data.clone())
        }
        (Net::Receive, [udp, count]) => receive(udp, count, symbols, stop),
        (Net::Local, [handle]) => {
            let holds = handle_of(handle)?.holds;
            address(opened(handle, Some(holds))?.0.local, symbols)
        }
        (Net::Peer, [socket]) => address(opened(socket, Some(Holds::Socket))?.0.peer, symbols),
        (Net::Lookup, [host]) => lookup(&host_of(host)?, &Wait::of(stop, None), reach),
        (Net::Tls, [socket]) => tls(socket, stop).map(|()| socket.clone()),
        (Net::WebsocketConnect, [url]) => websocket::connect(url, stop, reach),
        (Net::WebsocketSend, [socket, data]) => websocket::send(socket, data, stop),
        (Net::WebsocketReceive, [socket]) => websocket::receive(socket, stop),
        (Net::Granted, [host, port]) => Ok(truth(reach.host(&host_of(host)?, Some(port_of(port)?)).is_ok())),
        _ => Err(Fault::ArgumentCount(culprit(name))),
    }
}

fn host_of(host: &Value) -> Result<String, Fault> {
    match host {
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

fn handle_of(value: &Value) -> Result<&Handle, Fault> {
    match value {
        Value::Handle(handle) => Ok(handle),
        other => Err(Fault::NotA(culprit(":socket, :listener, :udp or :websocket"), culprit(other))),
    }
}

fn opened(value: &Value, wanted: Option<Holds>) -> Result<(&Handle, RefMut<'_, Option<Open>>), Fault> {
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
    if open.is_none() && wanted.is_some() {
        return Err(Fault::Closed(culprit(value)));
    }
    Ok((handle, open))
}

pub(crate) fn reading<T>(value: &Value, read: impl FnOnce(&mut Reader) -> T) -> Result<Option<T>, Fault> {
    let (_, mut open) = match opened(value, Some(Holds::Reader)) {
        Err(Fault::Closed(_)) => return Ok(None),
        opened => opened?,
    };
    let Some(Open::Reader(reader)) = &mut *open else { unreachable!("a reader holds what it reads") };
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
    let (sender, receiver) = mpsc::channel();
    if let Err(refused) = thread::Builder::new().spawn(move || drop(sender.send(work()))) {
        return Ok(Err(refused));
    }
    loop {
        match receiver.recv_timeout(wait.tick()) {
            Ok(done) => return Ok(done),
            Err(RecvTimeoutError::Timeout) => {
                if let Some(over) = wait.pause()? {
                    return Ok(Err(over));
                }
            }
            Err(RecvTimeoutError::Disconnected) => unreachable!("the waited work always sends"),
        }
    }
}

fn waiting(error: &io::Error) -> bool {
    matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted)
}

fn failed(what: String) -> impl FnOnce(io::Error) -> Fault {
    move |error| Fault::Network(what, error)
}

fn socket(stream: TcpStream) -> io::Result<Handle> {
    stream.set_read_timeout(Some(TICK))?;
    stream.set_write_timeout(Some(TICK))?;
    let (local, peer) = (stream.local_addr(), stream.peer_addr());
    Ok(Handle::made(Holds::Socket, local, peer, Open::Socket(Stream::Plain(stream), Vec::new())))
}

fn connect(host: &str, port: u16, wait: &Wait<'_>, reach: &Reach) -> Result<Value, Fault> {
    reach.host(host, Some(port)).map_err(failed(format!("cannot connect to {}", place(host, port))))?;
    let target = host.to_owned();
    let deadline = wait.within.and_then(|within| wait.started.checked_add(within));
    let connected = waited(wait, move || joined(&target, port, deadline))?.and_then(socket);
    let mut connected = connected.map_err(failed(format!("cannot connect to {}", place(host, port))))?;
    connected.host = Some(host.to_owned());
    if let Some(within) = wait.within {
        connected.limit(within).map_err(failed(format!("cannot connect to {}", place(host, port))))?;
    }
    Ok(connected.value())
}

fn joined(host: &str, port: u16, deadline: Option<Instant>) -> io::Result<TcpStream> {
    let Some(deadline) = deadline else { return TcpStream::connect((host, port)) };
    let mut failed = None;
    for address in (host, port).to_socket_addrs()? {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        match TcpStream::connect_timeout(&address, left).and_then(confirmed) {
            Ok(stream) => return Ok(stream),
            Err(error) if error.kind() == io::ErrorKind::TimedOut => return Err(io::ErrorKind::TimedOut.into()),
            Err(error) => failed = Some(error),
        }
    }
    Err(failed.unwrap_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "could not resolve to any addresses")))
}

fn confirmed(stream: TcpStream) -> io::Result<TcpStream> {
    match stream.take_error()? {
        Some(error) => Err(error),
        None => stream.peer_addr().map(|_| stream),
    }
}

fn listen(host: &str, port: u16, wait: &Wait<'_>, reach: &Reach) -> Result<Value, Fault> {
    reach.host(host, Some(port)).map_err(failed(format!("cannot listen on {}", place(host, port))))?;
    let target = host.to_owned();
    let bound = waited(wait, move || TcpListener::bind((target.as_str(), port)).and_then(patient))?;
    let listener = bound.map_err(failed(format!("cannot listen on {}", place(host, port))))?;
    let none = Err(io::ErrorKind::NotConnected.into());
    Ok(Handle::made(Holds::Listener, listener.local_addr(), none, Open::Listener(listener)).value())
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn patient(listener: TcpListener) -> io::Result<TcpListener> {
    let socket = TcpStream::from(OwnedFd::from(listener));
    socket.set_read_timeout(Some(POLL))?;
    Ok(OwnedFd::from(socket).into())
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn patient(listener: TcpListener) -> io::Result<TcpListener> {
    listener.set_nonblocking(true)?;
    Ok(listener)
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn rested(_: &TcpListener, pause: Duration) -> Duration {
    pause
}

#[cfg(any(
    target_vendor = "apple",
    target_os = "freebsd",
    target_os = "netbsd",
    target_os = "openbsd",
    target_os = "dragonfly"
))]
fn rested(listener: &TcpListener, pause: Duration) -> Duration {
    use std::os::fd::AsRawFd;

    const POLLIN: i16 = 1;

    #[repr(C)]
    #[expect(dead_code, reason = "the system reads the place and the events and writes those that happened")]
    struct Waited {
        place: i32,
        events: i16,
        happened: i16,
    }

    unsafe extern "C" {
        fn poll(waited: *mut Waited, count: u32, milliseconds: i32) -> i32;
    }

    let mut waited = Waited { place: listener.as_raw_fd(), events: POLLIN, happened: 0 };
    let milliseconds = i32::try_from(POLL.as_millis()).unwrap_or(i32::MAX);
    unsafe { poll(&raw mut waited, 1, milliseconds) };
    pause
}

#[cfg(not(any(
    target_os = "linux",
    target_os = "android",
    target_vendor = "apple",
    target_os = "freebsd",
    target_os = "netbsd",
    target_os = "openbsd",
    target_os = "dragonfly"
)))]
fn rested(_: &TcpListener, pause: Duration) -> Duration {
    thread::sleep(pause);
    (pause * 2).min(POLL)
}

fn accept(value: &Value, stop: &AtomicBool) -> Result<Value, Fault> {
    let (_, open) = opened(value, Some(Holds::Listener))?;
    let Some(Open::Listener(listener)) = &*open else { unreachable!("a listener holds a listener") };
    let cannot = || failed(format!("cannot accept on {}", culprit(value)));
    let mut pause = SOON;
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                let made = stream.set_nonblocking(false).and_then(|()| socket(stream));
                return made.map(Handle::value).map_err(cannot());
            }
            Err(error) if waiting(&error) => {
                stopped(stop)?;
                pause = rested(listener, pause);
            }
            Err(error) => return Err(cannot()(error)),
        }
    }
}

fn count_of(count: &Value) -> Result<usize, Fault> {
    usize::try_from(whole(count)?).ok().filter(|&count| count > 0).ok_or_else(|| Fault::CountBelowOne(culprit(count)))
}

fn filled(stream: &mut Stream, into: &mut Vec<u8>, most: usize, wait: &Wait<'_>) -> io::Result<Result<usize, Fault>> {
    let start = into.len();
    into.resize(start + most, 0);
    loop {
        let paused = wait.pause();
        if !matches!(paused, Ok(None)) {
            into.truncate(start);
        }
        match paused {
            Ok(None) => {}
            Ok(Some(over)) => return Err(over),
            Err(fault) => return Ok(Err(fault)),
        }
        match stream.read(&mut into[start..]) {
            Ok(read) => {
                into.truncate(start + read);
                return Ok(Ok(read));
            }
            Err(error) if waiting(&error) => {}
            Err(error) => {
                into.truncate(start);
                return Err(error);
            }
        }
    }
}

fn taken(stream: &mut Stream, kept: &mut Vec<u8>, most: usize, wait: &Wait<'_>) -> io::Result<Result<Vec<u8>, Fault>> {
    if !kept.is_empty() {
        return Ok(Ok(kept.drain(..most.min(kept.len())).collect()));
    }
    let mut read = Vec::new();
    Ok(filled(stream, &mut read, most, wait)?.map(|_| read))
}

enum Lined {
    Line(Vec<u8>, usize),
    Ended,
    Past,
}

fn line_bytes(stream: &mut Stream, kept: &mut Vec<u8>, wait: &Wait<'_>) -> io::Result<Result<Option<Vec<u8>>, Fault>> {
    Ok(line_within(stream, kept, wait, usize::MAX)?.map(|lined| match lined {
        Lined::Line(line, _) => Some(line),
        Lined::Ended => None,
        Lined::Past => unreachable!("no line passes usize::MAX bytes"),
    }))
}

fn line_within(
    stream: &mut Stream,
    kept: &mut Vec<u8>,
    wait: &Wait<'_>,
    most: usize,
) -> io::Result<Result<Lined, Fault>> {
    let mut searched = 0;
    loop {
        let end = kept.len().min(most);
        if let Some(at) = kept[searched..end].iter().position(|&byte| byte == b'\n') {
            let mut line: Vec<u8> = kept.drain(..=searched + at).collect();
            let length = line.len();
            line.pop();
            line.pop_if(|last| *last == b'\r');
            return Ok(Ok(Lined::Line(line, length)));
        }
        if kept.len() >= most {
            return Ok(Ok(Lined::Past));
        }
        searched = end;
        match filled(stream, kept, LINE, wait)? {
            Ok(0) if kept.is_empty() => return Ok(Ok(Lined::Ended)),
            Ok(0) => {
                let line = std::mem::take(kept);
                let length = line.len();
                return Ok(Ok(Lined::Line(line, length)));
            }
            Ok(_) => {}
            Err(fault) => return Ok(Err(fault)),
        }
    }
}

fn not_http(handle: &Handle, part: &str) -> Fault {
    let what = if handle.host.is_some() { "not an HTTP response" } else { "not an HTTP request" };
    Fault::Network(what.to_owned(), io::Error::new(io::ErrorKind::InvalidData, format!("{part} past 65,536 bytes")))
}

fn head(value: &Value, stop: &AtomicBool) -> Result<Value, Fault> {
    let (handle, mut open) = opened(value, Some(Holds::Socket))?;
    let Some(Open::Socket(stream, kept)) = &mut *open else { unreachable!("a socket holds a stream") };
    let wait = Wait::of(stop, handle.within.get());
    let mut lines = Vec::new();
    let mut left = HEAD;
    loop {
        match line_within(stream, kept, &wait, left).map_err(failed(format!("cannot read {}", culprit(value))))?? {
            Lined::Line(line, _) if line.is_empty() => break,
            Lined::Line(line, length) => {
                left -= length;
                match String::from_utf8(line) {
                    Ok(text) => lines.push(Value::string(text)),
                    Err(error) => return Err(Fault::NotText(culprit(bytes(&error.into_bytes())))),
                }
            }
            Lined::Ended => break,
            Lined::Past => return Err(not_http(handle, "a head")),
        }
    }
    Ok(Value::listed(lines))
}

fn read(value: &Value, count: &Value, stop: &AtomicBool) -> Result<Value, Fault> {
    let (handle, mut open) = opened(value, Some(Holds::Socket))?;
    let count = count_of(count)?;
    let Some(Open::Socket(stream, kept)) = &mut *open else { unreachable!("a socket holds a stream") };
    let wait = Wait::of(stop, handle.within.get());
    let read =
        taken(stream, kept, count.min(CHUNK), &wait).map_err(failed(format!("cannot read {}", culprit(value))))??;
    Ok(bytes(&read))
}

fn line(value: &Value, end: &Value, stop: &AtomicBool) -> Result<Value, Fault> {
    let (handle, mut open) = opened(value, Some(Holds::Socket))?;
    let Some(Open::Socket(stream, kept)) = &mut *open else { unreachable!("a socket holds a stream") };
    let wait = Wait::of(stop, handle.within.get());
    let line = line_bytes(stream, kept, &wait).map_err(failed(format!("cannot read {}", culprit(value))))??;
    let Some(line) = line else { return Ok(end.clone()) };
    match String::from_utf8(line) {
        Ok(text) => Ok(Value::string(text)),
        Err(error) => Err(Fault::NotText(culprit(bytes(&error.into_bytes())))),
    }
}

fn frame(value: &Value, kind: &Value, length: &Value) -> Result<Value, Fault> {
    let (handle, _) = opened(value, Some(Holds::Socket))?;
    let framing = match kind {
        Value::Keyword(kind) if kind.name() == "length" => Framing::Length(u64::try_from(whole(length)?).unwrap_or(0)),
        Value::Keyword(kind) if kind.name() == "chunked" => Framing::Chunked(0),
        _ => Framing::Close,
    };
    handle.framing.set(framing);
    Ok(Value::Empty)
}

fn next(value: &Value, end: &Value, stop: &AtomicBool) -> Result<Value, Fault> {
    let (handle, mut open) = opened(value, Some(Holds::Socket))?;
    let Some(Open::Socket(stream, kept)) = &mut *open else { unreachable!("a socket holds a stream") };
    let wait = Wait::of(stop, handle.within.get());
    let cannot = || failed(format!("cannot read {}", culprit(value)));
    let early = || cannot()(io::Error::new(io::ErrorKind::UnexpectedEof, "the body ended early"));
    loop {
        match handle.framing.get() {
            Framing::Ended | Framing::Length(0) => {
                handle.framing.set(Framing::Ended);
                return Ok(end.clone());
            }
            Framing::Length(left) => {
                let read = taken(stream, kept, usize::try_from(left).unwrap_or(CHUNK).min(CHUNK), &wait)
                    .map_err(cannot())??;
                if read.is_empty() {
                    return Err(early());
                }
                handle.framing.set(Framing::Length(left - read.len() as u64));
                return Ok(bytes(&read));
            }
            Framing::Close => {
                let read = taken(stream, kept, CHUNK, &wait).map_err(cannot())??;
                if read.is_empty() {
                    handle.framing.set(Framing::Ended);
                    return Ok(end.clone());
                }
                return Ok(bytes(&read));
            }
            Framing::Chunked(0) => {
                let line = match line_within(stream, kept, &wait, HEAD).map_err(cannot())?? {
                    Lined::Line(line, _) => line,
                    Lined::Ended => return Err(early()),
                    Lined::Past => return Err(not_http(handle, "a chunk size line")),
                };
                let written = String::from_utf8_lossy(&line);
                let size = written.split(';').next().unwrap_or("").trim();
                let hexadecimal = !size.is_empty() && size.bytes().all(|byte| byte.is_ascii_hexdigit());
                let Some(size) = u64::from_str_radix(size, 16).ok().filter(|_| hexadecimal) else {
                    return Err(cannot()(io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!("not a chunk size: {size}"),
                    )));
                };
                if size == 0 {
                    let mut left = HEAD;
                    loop {
                        match line_within(stream, kept, &wait, left).map_err(cannot())?? {
                            Lined::Line(trailer, length) if !trailer.is_empty() => left -= length,
                            Lined::Line(..) | Lined::Ended => break,
                            Lined::Past => return Err(not_http(handle, "trailers")),
                        }
                    }
                    handle.framing.set(Framing::Ended);
                    return Ok(end.clone());
                }
                handle.framing.set(Framing::Chunked(size));
            }
            Framing::Chunked(left) => {
                let read = taken(stream, kept, usize::try_from(left).unwrap_or(CHUNK).min(CHUNK), &wait)
                    .map_err(cannot())??;
                if read.is_empty() {
                    return Err(early());
                }
                let left = left - read.len() as u64;
                if left == 0 {
                    match line_within(stream, kept, &wait, HEAD).map_err(cannot())?? {
                        Lined::Line(..) => {}
                        Lined::Ended => return Err(early()),
                        Lined::Past => return Err(not_http(handle, "a line ending a chunk")),
                    }
                }
                handle.framing.set(Framing::Chunked(left));
                return Ok(bytes(&read));
            }
        }
    }
}

fn within(value: &Value, seconds: &Value) -> Result<Value, Fault> {
    let (handle, open) = opened(value, Some(Holds::Socket))?;
    drop(open);
    let within = duration(seconds)?;
    handle.limit(within).map_err(failed(format!("cannot limit {}", culprit(value))))?;
    Ok(Value::Empty)
}

fn chunk(value: &Value, data: &Value, stop: &AtomicBool) -> Result<Value, Fault> {
    if data.is_list() {
        write(value, &Value::string("0\r\n\r\n".to_owned()), stop)?;
        return Ok(Value::Empty);
    }
    let length: usize = data_of(data)?.pieces().iter().map(|piece| piece.len()).sum();
    if length > 0 {
        write(value, &Value::string(format!("{length:x}\r\n")), stop)?;
        write(value, data, stop)?;
        write(value, &Value::string("\r\n".to_owned()), stop)?;
    }
    Ok(data.clone())
}

fn write(value: &Value, data: &Value, stop: &AtomicBool) -> Result<(), Fault> {
    let (handle, mut open) = opened(value, Some(Holds::Socket))?;
    let held = data_of(data)?;
    let pieces = held.pieces();
    let Some(Open::Socket(stream, _)) = &mut *open else { unreachable!("a socket holds a stream") };
    let wait = Wait::of(stop, handle.within.get());
    sent(stream, &pieces, &wait).map_err(failed(format!("cannot write {}", culprit(value))))?
}

fn sent(stream: &mut Stream, pieces: &[&[u8]], wait: &Wait<'_>) -> io::Result<Result<(), Fault>> {
    for piece in pieces {
        let mut left = *piece;
        while !left.is_empty() {
            match wait.pause() {
                Ok(None) => {}
                Ok(Some(over)) => return Err(over),
                Err(fault) => return Ok(Err(fault)),
            }
            match stream.write(left) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(wrote) => left = &left[wrote..],
                Err(error) if waiting(&error) => {}
                Err(error) => return Err(error),
            }
        }
    }
    loop {
        match wait.pause() {
            Ok(None) => {}
            Ok(Some(over)) => return Err(over),
            Err(fault) => return Ok(Err(fault)),
        }
        match stream.flush() {
            Ok(()) => return Ok(Ok(())),
            Err(error) if waiting(&error) => {}
            Err(error) => return Err(error),
        }
    }
}

fn tls(value: &Value, stop: &AtomicBool) -> Result<(), Fault> {
    let (handle, mut open) = opened(value, Some(Holds::Socket))?;
    let Some(host) = handle.host.clone() else { return Err(Fault::NotNamed(culprit(value))) };
    if !matches!(&*open, Some(Open::Socket(Stream::Plain(_), _))) {
        return Err(Fault::Encrypted(culprit(value)));
    }
    let Some(Open::Socket(Stream::Plain(stream), kept)) = open.take() else { unreachable!("a plain socket is open") };
    let secured = secured(stream, &host, &kept, &Wait::of(stop, handle.within.get()))?;
    let secured = secured.map_err(failed(format!(
        "cannot start TLS with {}",
        place(&host, handle.peer.map_or(0, |peer| peer.port()))
    )))?;
    *open = Some(Open::Socket(secured, Vec::new()));
    Ok(())
}

#[cfg(feature = "tls")]
fn secured(mut stream: TcpStream, host: &str, kept: &[u8], wait: &Wait<'_>) -> Result<io::Result<Stream>, Fault> {
    use rustls::pki_types::ServerName;
    let name = match ServerName::try_from(host.to_owned()) {
        Ok(name) => name,
        Err(error) => return Ok(Err(io::Error::new(io::ErrorKind::InvalidInput, error))),
    };
    let mut connection = match rustls::ClientConnection::new(crate::tls::config(), name) {
        Ok(connection) => connection,
        Err(error) => return Ok(Err(io::Error::other(error))),
    };
    if !kept.is_empty() {
        let fed = connection.read_tls(&mut &kept[..]).and_then(|_| {
            connection
                .process_new_packets()
                .map(drop)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
        });
        if let Err(error) = fed {
            return Ok(Err(error));
        }
    }
    while connection.is_handshaking() {
        if let Some(over) = wait.pause()? {
            return Ok(Err(over));
        }
        match stepped(&mut connection, &mut stream) {
            Ok(0) => return Ok(Err(io::ErrorKind::UnexpectedEof.into())),
            Ok(_) => {}
            Err(error) if waiting(&error) => {}
            Err(error) => return Ok(Err(error)),
        }
    }
    Ok(Ok(Stream::Tls(Box::new(rustls::StreamOwned::new(connection, stream)))))
}

#[cfg(not(feature = "tls"))]
#[expect(clippy::unnecessary_wraps, reason = "it takes the place of the TLS build's, which a stop can end")]
fn secured(_: TcpStream, _: &str, _: &[u8], _: &Wait<'_>) -> Result<io::Result<Stream>, Fault> {
    Ok(Err(io::Error::other("this build has no TLS")))
}

fn udp(host: &str, port: u16, wait: &Wait<'_>, reach: &Reach) -> Result<Value, Fault> {
    reach.host(host, Some(port)).map_err(failed(format!("cannot bind {}", place(host, port))))?;
    let target = host.to_owned();
    let bound = waited(wait, move || {
        let socket = UdpSocket::bind((target.as_str(), port))?;
        socket.set_read_timeout(Some(TICK))?;
        Ok(socket)
    })?;
    let socket = bound.map_err(failed(format!("cannot bind {}", place(host, port))))?;
    let none = Err(io::ErrorKind::NotConnected.into());
    Ok(Handle::made(Holds::Udp, socket.local_addr(), none, Open::Udp(socket)).value())
}

fn send(value: &Value, data: &Value, (host, port): (&str, u16), stop: &AtomicBool, reach: &Reach) -> Result<(), Fault> {
    let (handle, open) = opened(value, Some(Holds::Udp))?;
    let bytes: Vec<u8> = data_of(data)?.pieces().concat();
    let Some(Open::Udp(socket)) = &*open else { unreachable!("a udp handle holds a socket") };
    let cannot = || failed(format!("cannot send to {}", place(host, port)));
    reach.host(host, Some(port)).map_err(cannot())?;
    let target = host.to_owned();
    let lookup = move || (target.as_str(), port).to_socket_addrs().map(Iterator::collect::<Vec<_>>);
    let addresses = waited(&Wait::of(stop, None), lookup)?;
    let addresses = addresses.map_err(cannot())?;
    let family = handle.local.map(|local| local.is_ipv4());
    let Some(address) = addresses.iter().find(|address| Some(address.is_ipv4()) == family).or(addresses.first()) else {
        return Err(cannot()(io::ErrorKind::NotFound.into()));
    };
    socket.send_to(&bytes, address).map(drop).map_err(cannot())
}

fn receive(value: &Value, count: &Value, symbols: &mut Symbols, stop: &AtomicBool) -> Result<Value, Fault> {
    let (_, open) = opened(value, Some(Holds::Udp))?;
    let count = count_of(count)?;
    let Some(Open::Udp(socket)) = &*open else { unreachable!("a udp handle holds a socket") };
    let mut packet = vec![0; DATAGRAM];
    loop {
        match socket.recv_from(&mut packet) {
            Ok((read, from)) => {
                packet.truncate(read.min(count));
                let data = (Value::Keyword(symbols.keyword("data")), bytes(&packet));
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
    let found = waited(wait, move || (target.as_str(), 0).to_socket_addrs().map(Iterator::collect::<Vec<_>>))?;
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

fn bytes(bytes: &[u8]) -> Value {
    Value::vector(Vector::of_bytes(&Item::Number(Element::Uint8), bytes))
}
