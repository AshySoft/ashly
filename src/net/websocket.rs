use std::cell::{Cell, RefCell};
use std::io;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use super::{
    Buffer, CHUNK, Framing, HEAD, Handle, Holds, Lined, Open, Stream, Wait, bytes, filled, line_within, opened, sent,
};
use crate::error::Fault;
use crate::grants::Reach;
use crate::http::request_target;
use crate::printer::culprit;
use crate::url::{Located, located, port_for};
use crate::value::Value;
use crate::writing::data_of;

const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
const MOST: usize = 1 << 28;
const CONTINUATION: u8 = 0;
const TEXT: u8 = 1;
const BINARY: u8 = 2;
const CLOSE: u8 = 8;
const PING: u8 = 9;
const PONG: u8 = 10;
const NORMAL: u16 = 1000;

pub(super) struct Websocket {
    stream: Stream,
    kept: Buffer,
    ended: bool,
}

impl Drop for Websocket {
    fn drop(&mut self) {
        if !self.ended {
            self.closing(&NORMAL.to_be_bytes());
        }
    }
}

impl Websocket {
    fn closing(&mut self, code: &[u8]) {
        self.ended = true;
        let unstopped = AtomicBool::new(false);
        if let Ok(frame) = framed(CLOSE, code) {
            let _ = sent(&mut self.stream, &[&frame], &Wait::of(&unstopped, Some(Duration::from_secs(1))));
        }
    }
}

enum Broken {
    Io(io::Error),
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

struct Header {
    start: usize,
    length: usize,
    mask: Option<[u8; 4]>,
}

fn settled<T>(done: Done<T>, what: impl FnOnce() -> String) -> Result<T, Fault> {
    match done {
        Ok(value) => Ok(value),
        Err(Broken::Io(error)) => Err(Fault::Network(what(), error)),
        Err(Broken::Fault(fault)) => Err(fault),
    }
}

fn broken(reason: impl Into<String>) -> Broken {
    Broken::Io(io::Error::new(io::ErrorKind::InvalidData, reason.into()))
}

pub(super) fn connect(url: &Value, stop: &AtomicBool, reach: &Reach) -> Result<Value, Fault> {
    let Some(text) = url.as_text() else { return Err(Fault::NotA(culprit(":string"), culprit(url))) };
    let located = located(&text)?;
    if !matches!(located.scheme.as_str(), "ws" | "wss") {
        return Err(Fault::NotAWebsocketUrl(culprit(url)));
    }
    let port = located.port.unwrap_or_default();
    let wait = Wait::of(stop, None);
    let socket = super::connect(&located.host, port, &wait, reach)?;
    if located.scheme == "wss" {
        super::tls(&socket, stop)?;
    }
    let Value::Handle(handle) = &socket else { unreachable!("connect gives a handle") };
    let Some(Open::Socket(mut stream, mut kept)) = handle.open.borrow_mut().take() else {
        unreachable!("a connected socket holds a stream")
    };
    let key = base64(&random::<16>()?);
    let shaken = handshake(&mut stream, &mut kept, &located, &key, &wait);
    settled(shaken, || format!("cannot open a WebSocket to {text}"))?;
    let opened = Websocket { stream, kept, ended: false };
    let made = Handle {
        holds: Holds::Websocket,
        host: handle.host.clone(),
        label: None,
        within: Cell::new(None),
        framing: Cell::new(Framing::Ended),
        local: handle.local,
        peer: handle.peer,
        open: RefCell::new(Some(Open::Websocket(opened))),
    };
    Ok(made.value())
}

fn handshake(stream: &mut Stream, kept: &mut Buffer, located: &Located, key: &str, wait: &Wait<'_>) -> Done<()> {
    let shown = if located.host.contains(':') { format!("[{}]", located.host) } else { located.host.clone() };
    let host = match located.port {
        Some(port) if Some(port) != port_for(&located.scheme) => format!("{shown}:{port}"),
        _ => shown,
    };
    let request = format!(
        "GET {} HTTP/1.1\r\nhost: {host}\r\nupgrade: websocket\r\nconnection: Upgrade\r\nsec-websocket-key: {key}\r\nsec-websocket-version: 13\r\nuser-agent: ashly\r\n\r\n",
        request_target(&located.path, &located.query)
    );
    sent(stream, &[request.as_bytes()], wait)??;
    let mut left = HEAD;
    let mut line = || -> Done<Option<Vec<u8>>> {
        match line_within(stream, kept, wait, left)?? {
            Lined::Line(line, length) => {
                left -= length;
                Ok(Some(line))
            }
            Lined::Ended => Ok(None),
            Lined::Past => Err(broken("a head past 65,536 bytes")),
        }
    };
    let status = line()?.unwrap_or_default();
    let status = String::from_utf8_lossy(&status).trim().to_owned();
    if status.split(' ').nth(1) != Some("101") {
        if status.is_empty() {
            return Err(broken("the server closed the connection"));
        }
        return Err(broken(format!("the server answered {status}")));
    }
    let mut accepted = None;
    while let Some(line) = line()? {
        if line.is_empty() {
            break;
        }
        let line = String::from_utf8_lossy(&line);
        if let Some((name, value)) = line.split_once(':')
            && name.trim().eq_ignore_ascii_case("sec-websocket-accept")
        {
            accepted = Some(value.trim().to_owned());
        }
    }
    if accepted.as_deref() != Some(accept(key).as_str()) {
        return Err(broken("the server did not accept the handshake"));
    }
    Ok(())
}

pub(super) fn send(value: &Value, data: &Value, stop: &AtomicBool) -> Result<Value, Fault> {
    let (_, mut open) = opened(value, Some(Holds::Websocket))?;
    let opcode = if matches!(data, Value::String(..)) { TEXT } else { BINARY };
    let payload = data_of(data)?.pieces().concat();
    let Some(Open::Websocket(socket)) = &mut *open else { unreachable!("a websocket holds a connection") };
    let done = if socket.ended {
        Err(Broken::Io(io::Error::new(io::ErrorKind::NotConnected, "the server closed the connection")))
    } else {
        let frame = framed(opcode, &payload)?;
        written(socket, &frame, &Wait::of(stop, None))
    };
    settled(done, || format!("cannot send on {}", culprit(value)))?;
    Ok(data.clone())
}

fn written(socket: &mut Websocket, frame: &[u8], wait: &Wait<'_>) -> Done<()> {
    Ok(sent(&mut socket.stream, &[frame], wait)??)
}

pub(super) fn receive(value: &Value, stop: &AtomicBool) -> Result<Value, Fault> {
    let (_, mut open) = opened(value, Some(Holds::Websocket))?;
    let Some(Open::Websocket(socket)) = &mut *open else { unreachable!("a websocket holds a connection") };
    let message = settled(message(socket, &Wait::of(stop, None)), || format!("cannot receive on {}", culprit(value)))?;
    match message {
        None => Ok(Value::False),
        Some((TEXT, data)) => match String::from_utf8(data) {
            Ok(text) => Ok(Value::string(text)),
            Err(error) => Err(Fault::NotText(culprit(bytes(&error.into_bytes())))),
        },
        Some((_, data)) => Ok(bytes(&data)),
    }
}

fn message(socket: &mut Websocket, wait: &Wait<'_>) -> Done<Option<(u8, Vec<u8>)>> {
    let mut gathered: Option<(u8, Vec<u8>)> = None;
    while !socket.ended {
        let Some((last, opcode, payload)) = frame(socket, wait)? else {
            socket.ended = true;
            if gathered.is_some() {
                return Err(broken("the connection ended inside a message"));
            }
            break;
        };
        match opcode {
            PING => {
                let pong = framed(PONG, &payload)?;
                written(socket, &pong, wait)?;
            }
            PONG => {}
            CLOSE => socket.closing(payload.get(..2).unwrap_or_default()),
            CONTINUATION | TEXT | BINARY => {
                let (kind, mut data) = match (opcode, gathered.take()) {
                    (CONTINUATION, Some(started)) => started,
                    (CONTINUATION, None) => return Err(broken("a continuation outside a message")),
                    (_, Some(_)) => return Err(broken("a message inside another")),
                    (kind, None) => (kind, Vec::new()),
                };
                data.extend(payload);
                if data.len() > MOST {
                    return Err(broken("a message past 256 MiB"));
                }
                if last {
                    return Ok(Some((kind, data)));
                }
                gathered = Some((kind, data));
            }
            other => return Err(broken(format!("a frame of unknown kind {other}"))),
        }
    }
    Ok(None)
}

fn frame(socket: &mut Websocket, wait: &Wait<'_>) -> Done<Option<(bool, u8, Vec<u8>)>> {
    loop {
        if let Some(Header { start, length, mask }) = header(&socket.kept)?
            && socket.kept.len() >= start + length
        {
            let head = socket.kept[0];
            let mut payload = socket.kept[start..start + length].to_vec();
            socket.kept.pass(start + length);
            if let Some(mask) = mask {
                for (at, byte) in payload.iter_mut().enumerate() {
                    *byte ^= mask[at % 4];
                }
            }
            return Ok(Some((head & 0x80 != 0, head & 0x0F, payload)));
        }
        if filled(&mut socket.stream, &mut socket.kept, CHUNK, wait)?? == 0 {
            if socket.kept.is_empty() {
                return Ok(None);
            }
            return Err(broken("the connection ended inside a frame"));
        }
    }
}

fn header(kept: &[u8]) -> Done<Option<Header>> {
    let Some(&second) = kept.get(1) else { return Ok(None) };
    let (length, at) = match second & 0x7F {
        126 => match kept.get(2..4) {
            Some(&[high, low]) => (u64::from(u16::from_be_bytes([high, low])), 4),
            _ => return Ok(None),
        },
        127 => match kept.get(2..10).and_then(|eight| <[u8; 8]>::try_from(eight).ok()) {
            Some(eight) => (u64::from_be_bytes(eight), 10),
            None => return Ok(None),
        },
        short => (u64::from(short), 2),
    };
    let length = usize::try_from(length).ok().filter(|&length| length <= MOST);
    let Some(length) = length else { return Err(broken("a message past 256 MiB")) };
    if second & 0x80 == 0 {
        return Ok(Some(Header { start: at, length, mask: None }));
    }
    match kept.get(at..at + 4).and_then(|four| <[u8; 4]>::try_from(four).ok()) {
        Some(mask) => Ok(Some(Header { start: at + 4, length, mask: Some(mask) })),
        None => Ok(None),
    }
}

fn framed(opcode: u8, payload: &[u8]) -> Result<Vec<u8>, Fault> {
    let mut frame = vec![0x80 | opcode];
    match payload.len() {
        length @ 0..=125 => frame.push(0x80 | u8::try_from(length).unwrap_or_default()),
        length @ 126..=0xFFFF => {
            frame.push(0x80 | 126);
            frame.extend(u16::try_from(length).unwrap_or_default().to_be_bytes());
        }
        length => {
            frame.push(0x80 | 127);
            frame.extend((length as u64).to_be_bytes());
        }
    }
    let mask = random::<4>()?;
    frame.extend(mask);
    frame.extend(payload.iter().enumerate().map(|(at, byte)| byte ^ mask[at % 4]));
    Ok(frame)
}

fn random<const N: usize>() -> Result<[u8; N], Fault> {
    let mut bytes = [0; N];
    crate::urandom::read(&mut bytes)?;
    Ok(bytes)
}

pub(crate) fn accept(key: &str) -> String {
    base64(&sha1(format!("{key}{GUID}").as_bytes()))
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut written = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for group in bytes.chunks(3) {
        let joined =
            group.iter().enumerate().fold(0_u32, |joined, (at, &byte)| joined | u32::from(byte) << (16 - 8 * at));
        for at in 0..4 {
            if at <= group.len() {
                written.push(char::from(LETTERS[(joined >> (18 - 6 * at) & 63) as usize]));
            } else {
                written.push('=');
            }
        }
    }
    written
}

fn sha1(bytes: &[u8]) -> [u8; 20] {
    let mut state: [u32; 5] = [0x6745_2301, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476, 0xC3D2_E1F0];
    let mut padded = bytes.to_vec();
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend((bytes.len() as u64 * 8).to_be_bytes());
    for block in padded.chunks(64) {
        let mut words = [0_u32; 80];
        for (word, four) in words.iter_mut().zip(block.chunks(4)) {
            *word = u32::from_be_bytes([four[0], four[1], four[2], four[3]]);
        }
        for at in 16..80 {
            words[at] = (words[at - 3] ^ words[at - 8] ^ words[at - 14] ^ words[at - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = state;
        for (at, word) in words.iter().enumerate() {
            let (mixed, constant) = match at {
                0..20 => ((b & c) | (!b & d), 0x5A82_7999),
                20..40 => (b ^ c ^ d, 0x6ED9_EBA1),
                40..60 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let next = a.rotate_left(5).wrapping_add(mixed).wrapping_add(e).wrapping_add(constant).wrapping_add(*word);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, next);
        }
        for (held, added) in state.iter_mut().zip([a, b, c, d, e]) {
            *held = held.wrapping_add(added);
        }
    }
    let mut digest = [0; 20];
    for (four, word) in digest.chunks_mut(4).zip(state) {
        four.copy_from_slice(&word.to_be_bytes());
    }
    digest
}

#[cfg(test)]
mod tests {
    use super::{accept, base64, sha1};

    #[test]
    fn the_handshake_answers_the_example_key_of_rfc_6455() {
        assert_eq!(accept("dGhlIHNhbXBsZSBub25jZQ=="), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
        assert_eq!([base64(b""), base64(b"f"), base64(b"fo"), base64(b"foobar")], ["", "Zg==", "Zm8=", "Zm9vYmFy"]);
        assert_eq!(sha1(b"abc").to_vec(), bytes("a9993e364706816aba3e25717850c26c9cd0d89d"));
        assert_eq!(sha1(&[b'a'; 1000]).to_vec(), bytes("291e9a6c66994949b57ba5e650361e98fc36b1ba"));
    }

    fn bytes(hex: &str) -> Vec<u8> {
        (0..hex.len()).step_by(2).map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap()).collect()
    }
}
