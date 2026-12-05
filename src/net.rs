use std::cell::{RefCell, RefMut};
use std::fmt;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use crate::error::Fault;
use crate::numbers::whole;
use crate::printer::culprit;
use crate::table::Table;
use crate::value::{Symbol, Symbols, Value};
use crate::vector::{Element, Item, Vector};
use crate::writing::pieces;

const TICK: Duration = Duration::from_millis(100);
const POLL: Duration = Duration::from_millis(10);
const CHUNK: usize = 65_536;
const LINE: usize = 8_192;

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
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Holds {
    Socket,
    Listener,
    Udp,
}

pub struct Handle {
    holds: Holds,
    host: Option<String>,
    local: Option<SocketAddr>,
    peer: Option<SocketAddr>,
    open: RefCell<Option<Open>>,
}

enum Open {
    Socket(Stream, Vec<u8>),
    Listener(TcpListener),
    Udp(UdpSocket),
}

enum Stream {
    Plain(TcpStream),
    #[cfg(feature = "tls")]
    Tls(Box<rustls::StreamOwned<rustls::ClientConnection, TcpStream>>),
}

impl Read for Stream {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.read(into),
            #[cfg(feature = "tls")]
            Self::Tls(stream) => stream.read(into),
        }
    }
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
            Self::Close | Self::Accept | Self::Local | Self::Peer | Self::Lookup | Self::Tls => (1, Some(1)),
            Self::Send => (4, Some(4)),
            _ => (2, Some(2)),
        }
    }
}

impl Handle {
    fn made(holds: Holds, local: io::Result<SocketAddr>, peer: io::Result<SocketAddr>, open: Open) -> Self {
        let (local, peer) = (local.ok(), peer.ok());
        Self { holds, host: None, local, peer, open: RefCell::new(Some(open)) }
    }

    fn value(self) -> Value {
        Value::Handle(Rc::new(self))
    }

    pub(crate) fn kind_code(&self) -> u64 {
        match self.holds {
            Holds::Socket => 0,
            Holds::Listener => 1,
            Holds::Udp => 2,
        }
    }

    pub(crate) fn type_name(&self) -> &'static str {
        match self.holds {
            Holds::Socket => "socket",
            Holds::Listener => "listener",
            Holds::Udp => "udp",
        }
    }
}

impl fmt::Display for Handle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let closed = if self.open.try_borrow().is_ok_and(|open| open.is_none()) { "closed " } else { "" };
        write!(f, "#[{closed}{}", self.type_name())?;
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
) -> Result<Value, Fault> {
    match (net, arguments) {
        (Net::Close, [handle]) => {
            opened(handle, None)?.1.take();
            Ok(Value::Empty)
        }
        (Net::Connect, [host, port]) => connect(&host_of(host)?, port_of(port)?, stop),
        (Net::Listen, [host, port]) => listen(&host_of(host)?, port_of(port)?, stop),
        (Net::Accept, [listener]) => accept(listener, stop),
        (Net::Read, [socket, count]) => read(socket, count, stop),
        (Net::Write, [socket, data]) => write(socket, data, stop).map(|()| data.clone()),
        (Net::Line, [socket, end]) => line(socket, end, stop),
        (Net::Udp, [host, port]) => udp(&host_of(host)?, port_of(port)?, stop),
        (Net::Send, [udp, data, host, port]) => {
            send(udp, data, &host_of(host)?, port_of(port)?, stop).map(|()| data.clone())
        }
        (Net::Receive, [udp, count]) => receive(udp, count, symbols, stop),
        (Net::Local, [handle]) => {
            let holds = handle_of(handle)?.holds;
            address(opened(handle, Some(holds))?.0.local, symbols)
        }
        (Net::Peer, [socket]) => address(opened(socket, Some(Holds::Socket))?.0.peer, symbols),
        (Net::Lookup, [host]) => lookup(&host_of(host)?, stop),
        (Net::Tls, [socket]) => tls(socket, stop).map(|()| socket.clone()),
        _ => Err(Fault::ArgumentCount(culprit(name))),
    }
}

fn host_of(host: &Value) -> Result<String, Fault> {
    match host {
        Value::String(text) => Ok(text.to_string()),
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
        other => Err(Fault::NotA(culprit(":socket, :listener or :udp"), culprit(other))),
    }
}

fn opened(value: &Value, wanted: Option<Holds>) -> Result<(&Handle, RefMut<'_, Option<Open>>), Fault> {
    let handle = match (value, wanted) {
        (Value::Handle(handle), None) => handle,
        (Value::Handle(handle), Some(wanted)) if handle.holds == wanted => handle,
        (other, Some(Holds::Socket)) => return Err(Fault::NotA(culprit(":socket"), culprit(other))),
        (other, Some(Holds::Listener)) => return Err(Fault::NotA(culprit(":listener"), culprit(other))),
        (other, Some(Holds::Udp)) => return Err(Fault::NotA(culprit(":udp"), culprit(other))),
        (other, None) => return handle_of(other).map(|_| unreachable!("a handle is opened above")),
    };
    let open = handle.open.borrow_mut();
    if open.is_none() && wanted.is_some() {
        return Err(Fault::Closed(culprit(value)));
    }
    Ok((handle, open))
}

fn stopped(stop: &AtomicBool) -> Result<(), Fault> {
    if stop.swap(false, Ordering::Relaxed) { Err(Fault::Stopped) } else { Ok(()) }
}

fn waited<T: Send + 'static>(stop: &AtomicBool, work: impl FnOnce() -> T + Send + 'static) -> Result<T, Fault> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || drop(sender.send(work())));
    loop {
        match receiver.recv_timeout(TICK) {
            Ok(done) => return Ok(done),
            Err(RecvTimeoutError::Timeout) => stopped(stop)?,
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

fn connect(host: &str, port: u16, stop: &AtomicBool) -> Result<Value, Fault> {
    let target = host.to_owned();
    let connected = waited(stop, move || TcpStream::connect((target.as_str(), port)))?.and_then(socket);
    let mut connected = connected.map_err(failed(format!("cannot connect to {}", place(host, port))))?;
    connected.host = Some(host.to_owned());
    Ok(connected.value())
}

fn listen(host: &str, port: u16, stop: &AtomicBool) -> Result<Value, Fault> {
    let target = host.to_owned();
    let bound = waited(stop, move || {
        let listener = TcpListener::bind((target.as_str(), port))?;
        listener.set_nonblocking(true)?;
        Ok(listener)
    })?;
    let listener = bound.map_err(failed(format!("cannot listen on {}", place(host, port))))?;
    let none = Err(io::ErrorKind::NotConnected.into());
    Ok(Handle::made(Holds::Listener, listener.local_addr(), none, Open::Listener(listener)).value())
}

fn accept(value: &Value, stop: &AtomicBool) -> Result<Value, Fault> {
    let (_, open) = opened(value, Some(Holds::Listener))?;
    let Some(Open::Listener(listener)) = &*open else { unreachable!("a listener holds a listener") };
    let cannot = || failed(format!("cannot accept on {}", culprit(value)));
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                let made = stream.set_nonblocking(false).and_then(|()| socket(stream));
                return made.map(Handle::value).map_err(cannot());
            }
            Err(error) if waiting(&error) => {
                stopped(stop)?;
                thread::sleep(POLL);
            }
            Err(error) => return Err(cannot()(error)),
        }
    }
}

fn count_of(count: &Value) -> Result<usize, Fault> {
    usize::try_from(whole(count)?).ok().filter(|&count| count > 0).ok_or_else(|| Fault::CountBelowOne(culprit(count)))
}

fn filled(stream: &mut Stream, into: &mut Vec<u8>, most: usize, stop: &AtomicBool) -> io::Result<Result<usize, Fault>> {
    let start = into.len();
    into.resize(start + most, 0);
    loop {
        match stream.read(&mut into[start..]) {
            Ok(read) => {
                into.truncate(start + read);
                return Ok(Ok(read));
            }
            Err(error) if waiting(&error) => {
                if let Err(fault) = stopped(stop) {
                    into.truncate(start);
                    return Ok(Err(fault));
                }
            }
            Err(error) => {
                into.truncate(start);
                return Err(error);
            }
        }
    }
}

fn read(value: &Value, count: &Value, stop: &AtomicBool) -> Result<Value, Fault> {
    let (_, mut open) = opened(value, Some(Holds::Socket))?;
    let count = count_of(count)?;
    let Some(Open::Socket(stream, kept)) = &mut *open else { unreachable!("a socket holds a stream") };
    if !kept.is_empty() {
        let taken: Vec<u8> = kept.drain(..count.min(kept.len())).collect();
        return Ok(bytes(&taken));
    }
    let mut read = Vec::new();
    filled(stream, &mut read, count.min(CHUNK), stop).map_err(failed(format!("cannot read {}", culprit(value))))??;
    Ok(bytes(&read))
}

fn line(value: &Value, end: &Value, stop: &AtomicBool) -> Result<Value, Fault> {
    let (_, mut open) = opened(value, Some(Holds::Socket))?;
    let Some(Open::Socket(stream, kept)) = &mut *open else { unreachable!("a socket holds a stream") };
    let mut searched = 0;
    let mut line = loop {
        if let Some(at) = kept[searched..].iter().position(|&byte| byte == b'\n') {
            let mut line: Vec<u8> = kept.drain(..=searched + at).collect();
            line.pop();
            line.pop_if(|last| *last == b'\r');
            break line;
        }
        searched = kept.len();
        if filled(stream, kept, LINE, stop).map_err(failed(format!("cannot read {}", culprit(value))))?? == 0 {
            if kept.is_empty() {
                return Ok(end.clone());
            }
            break std::mem::take(kept);
        }
    };
    match String::from_utf8(std::mem::take(&mut line)) {
        Ok(text) => Ok(Value::String(Rc::new(text))),
        Err(error) => Err(Fault::NotText(culprit(bytes(&error.into_bytes())))),
    }
}

fn write(value: &Value, data: &Value, stop: &AtomicBool) -> Result<(), Fault> {
    let (_, mut open) = opened(value, Some(Holds::Socket))?;
    let pieces = pieces(data)?;
    let Some(Open::Socket(stream, _)) = &mut *open else { unreachable!("a socket holds a stream") };
    let cannot = || failed(format!("cannot write {}", culprit(value)));
    for piece in pieces {
        let mut left = piece;
        while !left.is_empty() {
            match stream.write(left) {
                Ok(0) => return Err(cannot()(io::ErrorKind::WriteZero.into())),
                Ok(wrote) => left = &left[wrote..],
                Err(error) if waiting(&error) => stopped(stop)?,
                Err(error) => return Err(cannot()(error)),
            }
        }
    }
    loop {
        match stream.flush() {
            Ok(()) => return Ok(()),
            Err(error) if waiting(&error) => stopped(stop)?,
            Err(error) => return Err(cannot()(error)),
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
    let secured = secured(stream, &host, &kept, stop)?;
    let secured = secured.map_err(failed(format!(
        "cannot start TLS with {}",
        place(&host, handle.peer.map_or(0, |peer| peer.port()))
    )))?;
    *open = Some(Open::Socket(secured, Vec::new()));
    Ok(())
}

#[cfg(feature = "tls")]
fn secured(mut stream: TcpStream, host: &str, kept: &[u8], stop: &AtomicBool) -> Result<io::Result<Stream>, Fault> {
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
        match connection.complete_io(&mut stream) {
            Ok((0, 0)) => return Ok(Err(io::ErrorKind::UnexpectedEof.into())),
            Ok(_) => {}
            Err(error) if waiting(&error) => stopped(stop)?,
            Err(error) => return Ok(Err(error)),
        }
    }
    Ok(Ok(Stream::Tls(Box::new(rustls::StreamOwned::new(connection, stream)))))
}

#[cfg(not(feature = "tls"))]
#[expect(clippy::unnecessary_wraps, reason = "it takes the place of the TLS build's, which a stop can end")]
fn secured(_: TcpStream, _: &str, _: &[u8], _: &AtomicBool) -> Result<io::Result<Stream>, Fault> {
    Ok(Err(io::Error::other("this build has no TLS")))
}

fn udp(host: &str, port: u16, stop: &AtomicBool) -> Result<Value, Fault> {
    let target = host.to_owned();
    let bound = waited(stop, move || {
        let socket = UdpSocket::bind((target.as_str(), port))?;
        socket.set_read_timeout(Some(TICK))?;
        Ok(socket)
    })?;
    let socket = bound.map_err(failed(format!("cannot bind {}", place(host, port))))?;
    let none = Err(io::ErrorKind::NotConnected.into());
    Ok(Handle::made(Holds::Udp, socket.local_addr(), none, Open::Udp(socket)).value())
}

fn send(value: &Value, data: &Value, host: &str, port: u16, stop: &AtomicBool) -> Result<(), Fault> {
    let (handle, open) = opened(value, Some(Holds::Udp))?;
    let bytes: Vec<u8> = pieces(data)?.concat();
    let Some(Open::Udp(socket)) = &*open else { unreachable!("a udp handle holds a socket") };
    let cannot = || failed(format!("cannot send to {}", place(host, port)));
    let target = host.to_owned();
    let addresses = waited(stop, move || (target.as_str(), port).to_socket_addrs().map(Iterator::collect::<Vec<_>>))?;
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
    let mut packet = vec![0; count.min(CHUNK)];
    loop {
        match socket.recv_from(&mut packet) {
            Ok((read, from)) => {
                packet.truncate(read);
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
        (Value::Keyword(symbols.keyword("host")), Value::String(Rc::new(address.ip().to_string()))),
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
    Ok(Value::Table(Rc::new(table)))
}

fn lookup(host: &str, stop: &AtomicBool) -> Result<Value, Fault> {
    let target = host.to_owned();
    let found = waited(stop, move || (target.as_str(), 0).to_socket_addrs().map(Iterator::collect::<Vec<_>>))?;
    let found = found.map_err(failed(format!("cannot look up {host}")))?;
    let mut addresses: Vec<String> = Vec::new();
    for address in found {
        let shown = address.ip().to_string();
        if !addresses.contains(&shown) {
            addresses.push(shown);
        }
    }
    Ok(Value::listed(addresses.into_iter().map(|address| Value::String(Rc::new(address)))))
}

fn bytes(bytes: &[u8]) -> Value {
    Value::Vector(Rc::new(Vector::of_bytes(&Item::Number(Element::Uint8), bytes)))
}
