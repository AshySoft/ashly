use std::io;
use std::mem;
use std::sync::atomic::AtomicBool;

use super::{Broken, CHUNK, Connection, Done, GOODBYE, Handle, Holds, Open, Wait, connected, opened};
use crate::builtins::truth;
use crate::encodings::{bytes, text, vector};
use crate::error::Fault;
use crate::http::request_target;
use crate::layout::{Array, Maybe, Words};
use crate::printer::culprit;
use crate::url::{Located, located, port_for};
use crate::value::Value;

const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
const MOST: usize = 1 << 28;
const CONTINUATION: u8 = 0;
const TEXT: u8 = 1;
const BINARY: u8 = 2;
const CLOSE: u8 = 8;
const PING: u8 = 9;
const PONG: u8 = 10;
const NORMAL: u16 = 1000;

#[repr(C)]
pub(super) struct Websocket {
    pub(super) connection: Connection,
    stage: Stage,
    gathered: Maybe<Message>,
}

#[repr(u8)]
enum Stage {
    Opening { url: Words, accept: Words },
    Open,
    Ended,
}

#[repr(C)]
struct Message {
    kind: u8,
    data: Array<u8>,
}

impl Drop for Websocket {
    fn drop(&mut self) {
        if self.connection.secured.get().is_none()
            && let Ok(frame) = self.goodbye()
        {
            let _ = self.connection.send(&[&frame], &Wait::goodbye());
        }
    }
}

struct Header {
    start: usize,
    length: usize,
    mask: Option<[u8; 4]>,
}

enum Received {
    Message(u8, Vec<u8>),
    Answer(Vec<u8>),
    Goodbye(Vec<u8>),
    Ended,
}

fn broken(reason: impl Into<String>) -> Broken {
    Broken::Io(io::Error::new(io::ErrorKind::InvalidData, reason.into()))
}

fn place(url: &Value) -> Result<Located, Fault> {
    let located = located(&url.as_text().ok_or_else(|| Fault::NotA(culprit(":string"), culprit(url)))?)?;
    match located.scheme.as_str() {
        "ws" | "wss" => Ok(located),
        _ => Err(Fault::NotAWebsocketUrl(culprit(url))),
    }
}

pub(super) fn url(url: &Value) -> Result<Value, Fault> {
    let located = place(url)?;
    let port = Value::Integer(located.port.unwrap_or_default().into());
    Ok(Value::listed([truth(located.scheme == "wss"), Value::string(located.host), port]))
}

pub(super) fn open(socket: &Value, url: &Value) -> Result<Value, Fault> {
    let located = place(url)?;
    let key = base64(&random::<16>()?);
    let shown = if located.host.contains(':') { format!("[{}]", located.host) } else { located.host.clone() };
    let host = match located.port {
        Some(port) if Some(port) != port_for(&located.scheme) => format!("{shown}:{port}"),
        _ => shown,
    };
    let request = format!(
        "GET {} HTTP/1.1\r\nhost: {host}\r\nupgrade: websocket\r\nconnection: Upgrade\r\nsec-websocket-key: {key}\r\nsec-websocket-version: 13\r\nuser-agent: ashly\r\n\r\n",
        request_target(&located.path, &located.query)
    );
    let (handle, mut connected) = opened(socket, Some(Holds::Socket))?;
    let Some(Open::Socket(connection)) = connected.take() else { unreachable!("a socket holds a connection") };
    let url = Words::from(&*url.as_text().expect("a URL is text"));
    let stage = Stage::Opening { url, accept: Words::from(accept(&key)) };
    let opened = Open::Websocket(Websocket { connection, stage, gathered: Maybe::Nothing });
    let [local, peer] = handle.addresses();
    let made = Handle::made(Holds::Websocket, local, peer, opened);
    Ok(Value::listed([made.value(), Value::string(request)]))
}

pub(super) fn accepted(value: &Value, started: &Value, stop: &AtomicBool) -> Result<Value, Fault> {
    connected((value, Holds::Websocket, true), started, stop, |_, open, wait| {
        let Open::Websocket(websocket) = open else { unreachable!("a websocket holds a connection") };
        let head = websocket.connection.head(wait)?;
        let mut lines = head.iter().map(|line| String::from_utf8_lossy(line));
        let status = lines.next().unwrap_or_default().trim().to_owned();
        if status.split(' ').nth(1) != Some("101") {
            let closed = status.is_empty();
            return Err(broken(if closed { CLOSED.to_owned() } else { format!("the server answered {status}") }));
        }
        let named = |line: &str| {
            let (name, value) = line.split_once(':')?;
            name.trim().eq_ignore_ascii_case("sec-websocket-accept").then(|| value.trim().to_owned())
        };
        match &websocket.stage {
            Stage::Opening { accept, .. }
                if lines.filter_map(|line| named(&line)).next_back().as_deref() == Some(accept.as_str()) =>
            {
                websocket.stage = Stage::Open;
                Ok(Value::Empty)
            }
            _ => Err(broken("the server did not accept the handshake")),
        }
    })
}

const CLOSED: &str = "the server closed the connection";

impl Websocket {
    pub(super) fn opening(&self) -> Option<&str> {
        if let Stage::Opening { url, .. } = &self.stage { Some(url.as_str()) } else { None }
    }

    fn next(&mut self, wait: &Wait<'_>) -> Done<Received> {
        while !matches!(self.stage, Stage::Ended) {
            let Some((last, opcode, payload)) = self.frame(wait)? else {
                self.stage = Stage::Ended;
                if self.gathered.get().is_some() {
                    return Err(broken("the connection ended inside a message"));
                }
                break;
            };
            match opcode {
                PING => return Ok(Received::Answer(framed(PONG, &payload)?)),
                PONG => {}
                CLOSE => {
                    self.stage = Stage::Ended;
                    return Ok(Received::Goodbye(framed(CLOSE, payload.get(..2).unwrap_or_default())?));
                }
                CONTINUATION | TEXT | BINARY => {
                    let (kind, mut data) = match (opcode, self.gathered.take()) {
                        (CONTINUATION, Some(Message { kind, data })) => (kind, data.into_vec()),
                        (CONTINUATION, None) => return Err(broken("a continuation outside a message")),
                        (_, Some(_)) => return Err(broken("a message inside another")),
                        (kind, None) => (kind, Vec::new()),
                    };
                    data.extend(payload);
                    if data.len() > MOST {
                        return Err(broken("a message past 256 MiB"));
                    }
                    if last {
                        return Ok(Received::Message(kind, data));
                    }
                    self.gathered = Maybe::Just(Message { kind, data: Array::from(data) });
                }
                other => return Err(broken(format!("a frame of unknown kind {other}"))),
            }
        }
        Ok(Received::Ended)
    }

    pub(super) fn goodbye(&mut self) -> Result<Vec<u8>, Fault> {
        match mem::replace(&mut self.stage, Stage::Ended) {
            Stage::Open => framed(CLOSE, &NORMAL.to_be_bytes()),
            Stage::Opening { .. } | Stage::Ended => Ok(Vec::new()),
        }
    }

    fn frame(&mut self, wait: &Wait<'_>) -> Done<Option<(bool, u8, Vec<u8>)>> {
        let connection = &mut self.connection;
        loop {
            if let Some(Header { start, length, mask }) = header(&connection.kept)?
                && connection.kept.len() >= start + length
            {
                let head = connection.kept[0];
                let mut payload = connection.kept[start..start + length].to_vec();
                connection.kept.pass(start + length);
                if let Some(mask) = mask {
                    for (at, byte) in payload.iter_mut().enumerate() {
                        *byte ^= mask[at % 4];
                    }
                }
                return Ok(Some((head & 0x80 != 0, head & 0x0F, payload)));
            }
            if connection.more(CHUNK, wait)? == 0 {
                if connection.kept.is_empty() {
                    return Ok(None);
                }
                return Err(broken("the connection ended inside a frame"));
            }
        }
    }
}

pub(super) fn frame(value: &Value, data: &Value) -> Result<Value, Fault> {
    let (_, open) = opened(value, Some(Holds::Websocket))?;
    let opcode = if matches!(data, Value::String(..) | Value::Short(_)) { TEXT } else { BINARY };
    let payload = bytes(data)?;
    if let Maybe::Just(Open::Websocket(Websocket { stage: Stage::Ended, .. })) = &*open {
        let closed = io::Error::new(io::ErrorKind::NotConnected, CLOSED);
        return Err(Fault::Network(format!("cannot send on {}", culprit(value)), closed));
    }
    Ok(vector(&framed(opcode, &payload)?))
}

pub(super) fn next(value: &Value, started: &Value, stop: &AtomicBool) -> Result<Value, Fault> {
    connected((value, Holds::Websocket, true), started, stop, |handle, open, wait| {
        let Open::Websocket(websocket) = open else { unreachable!("a websocket holds a connection") };
        Ok(match websocket.next(wait)? {
            Received::Ended => Value::False,
            Received::Answer(frame) => Value::listed([vector(&frame), Value::False]),
            Received::Goodbye(frame) => {
                handle.within.set(Maybe::Just(GOODBYE.into()));
                Value::listed([vector(&frame), Value::True])
            }
            Received::Message(TEXT, data) => text(data)?,
            Received::Message(_, data) => vector(&data),
        })
    })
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
    use crate::tests::unhex;

    #[test]
    fn the_handshake_answers_the_example_key_of_rfc_6455() {
        assert_eq!(accept("dGhlIHNhbXBsZSBub25jZQ=="), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
        assert_eq!([base64(b""), base64(b"f"), base64(b"fo"), base64(b"foobar")], ["", "Zg==", "Zm8=", "Zm9vYmFy"]);
        assert_eq!(sha1(b"abc").to_vec(), unhex("a9993e364706816aba3e25717850c26c9cd0d89d"));
        assert_eq!(sha1(&[b'a'; 1000]).to_vec(), unhex("291e9a6c66994949b57ba5e650361e98fc36b1ba"));
    }
}
