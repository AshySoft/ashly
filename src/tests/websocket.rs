use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::Ordering;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::net::accepted;
use super::{interpreter, load, shown};
use crate::net::websocket::accept;

trait Duplex: Read + Write {}

impl<T: Read + Write> Duplex for T {}

type Play = fn(&mut dyn Duplex) -> Vec<String>;
type Reply = fn(&str) -> String;

fn websocket(text: &str) -> String {
    load(&format!("(require (ashly websocket))\n(require (ashly net))\n{text}"))
}

fn kind(call: &str) -> String {
    websocket(&format!("(try {call} (fn (e kind) kind))"))
}

fn head_of(stream: &mut dyn Duplex) -> String {
    let mut seen = Vec::new();
    let mut byte = [0];
    while !seen.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|read| read == 1) {
        seen.push(byte[0]);
    }
    String::from_utf8(seen).unwrap()
}

fn agreed(head: &str) -> String {
    let key = head.lines().find_map(|line| line.strip_prefix("sec-websocket-key: ")).unwrap();
    format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
        accept(key)
    )
}

fn answering(stream: &mut dyn Duplex, reply: Reply, play: Play) -> Vec<String> {
    let head = head_of(stream);
    stream.write_all(reply(&head).as_bytes()).unwrap();
    let mut seen = vec![head];
    seen.extend(play(stream));
    seen
}

fn serving(reply: Reply, play: Play) -> (u16, JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let played = thread::spawn(move || {
        let mut stream = accepted(&listener).unwrap();
        answering(&mut stream, reply, play)
    });
    (port, played)
}

fn sent(stream: &mut dyn Duplex, first: u8, payload: &[u8]) {
    let mut frame = vec![first];
    match payload.len() {
        length @ 0..=125 => frame.push(u8::try_from(length).unwrap()),
        length @ 126..=0xFFFF => {
            frame.push(126);
            frame.extend(u16::try_from(length).unwrap().to_be_bytes());
        }
        length => {
            frame.push(127);
            frame.extend((length as u64).to_be_bytes());
        }
    }
    frame.extend(payload);
    stream.write_all(&frame).unwrap();
}

fn received(stream: &mut dyn Duplex) -> Option<(u8, Vec<u8>)> {
    let mut head = [0; 2];
    stream.read_exact(&mut head).ok()?;
    assert_eq!(head[1] & 0x80, 0x80, "a client masks every frame");
    let length = match head[1] & 0x7F {
        126 => {
            let mut two = [0; 2];
            stream.read_exact(&mut two).unwrap();
            usize::from(u16::from_be_bytes(two))
        }
        127 => {
            let mut eight = [0; 8];
            stream.read_exact(&mut eight).unwrap();
            usize::try_from(u64::from_be_bytes(eight)).unwrap()
        }
        short => usize::from(short),
    };
    let mut mask = [0; 4];
    stream.read_exact(&mut mask).unwrap();
    let mut payload = vec![0; length];
    stream.read_exact(&mut payload).unwrap();
    for (at, byte) in payload.iter_mut().enumerate() {
        *byte ^= mask[at % 4];
    }
    Some((head[0], payload))
}

fn closes(stream: &mut dyn Duplex) -> Vec<String> {
    let mut seen = Vec::new();
    while let Some((first, payload)) = received(stream) {
        match first & 0x0F {
            8 => seen.push(format!("close {}", u16::from_be_bytes([payload[0], payload[1]]))),
            10 => seen.push(format!("pong {}", String::from_utf8_lossy(&payload))),
            _ => sent(stream, first, &payload),
        }
    }
    seen
}

#[test]
fn messages_go_both_ways_as_text_and_binary_and_the_handle_closes_after_its_last_use() {
    let (port, played) = serving(agreed, closes);
    let text = format!(
        "(let ((ws (websocket:connect \"ws://127.0.0.1:{port}/chat?room=a b\")))
           (list (type ws) (websocket:send ws \"h\u{e9}llo\") (websocket:receive ws) (websocket:send ws (vector :uint8 1 2))
                 (websocket:receive ws) (websocket:send ws \"\") (websocket:receive ws)
                 (length (websocket:send ws (fill :uint8 300))) (length (websocket:receive ws))
                 (length (websocket:send ws (fill :uint8 70000))) (length (websocket:receive ws))))"
    );
    let shown = websocket(&text);
    assert_eq!(shown, "(:websocket \"h\u{e9}llo\" \"h\u{e9}llo\" [1 2] [1 2] \"\" \"\" 300 300 70_000 70_000)");
    let seen = played.join().unwrap();
    assert!(
        seen[0].starts_with(&format!(
            "GET /chat?room=a%20b HTTP/1.1\r\nhost: 127.0.0.1:{port}\r\nupgrade: websocket\r\nconnection: Upgrade\r\nsec-websocket-key: "
        )),
        "{}",
        seen[0]
    );
    assert!(seen[0].ends_with("\r\nsec-websocket-version: 13\r\nuser-agent: ashly\r\n\r\n"), "{}", seen[0]);
    assert_eq!(seen[1..], ["close 1000"]);
}

#[test]
fn a_message_in_fragments_comes_whole_and_pings_between_them_are_answered() {
    let (port, played) = serving(agreed, |stream| {
        sent(stream, 0x89, b"one");
        sent(stream, 0x01, b"hel");
        sent(stream, 0x89, b"two");
        sent(stream, 0x80, b"lo");
        sent(stream, 0x02, &[1]);
        sent(stream, 0x80, &[2]);
        closes(stream)
    });
    let text = format!(
        "(let ((ws (websocket:connect \"ws://127.0.0.1:{port}/\"))) (list (websocket:receive ws) (websocket:receive ws)))"
    );
    assert_eq!(websocket(&text), "(\"hello\" [1 2])");
    assert_eq!(played.join().unwrap()[1..], ["pong one", "pong two", "close 1000"]);
}

#[test]
fn once_the_server_closes_receive_gives_false_and_a_send_is_an_error() {
    let (port, played) = serving(agreed, |stream| {
        sent(stream, 0x88, &1001_u16.to_be_bytes());
        closes(stream)
    });
    let text = format!(
        "(let ((ws (websocket:connect \"ws://127.0.0.1:{port}/\")))
           (list (websocket:receive ws) (websocket:receive ws) (try (websocket:send ws \"x\") (fn (e kind) kind))))"
    );
    assert_eq!(websocket(&text), "(false false :system)");
    assert_eq!(played.join().unwrap()[1..], ["close 1001"]);
    let (port, _) = serving(agreed, |_| Vec::new());
    let text = format!(
        "(let ((ws (websocket:connect \"ws://127.0.0.1:{port}/\"))) (websocket:receive ws) (websocket:send ws \"x\"))"
    );
    assert!(websocket(&text).ends_with("]: the server closed the connection"), "{}", websocket(&text));
}

#[test]
fn net_close_says_goodbye_once_and_a_closed_websocket_is_refused() {
    let (port, played) = serving(agreed, closes);
    let text = format!(
        "(let ((ws (websocket:connect \"ws://127.0.0.1:{port}/\"))) (net:close ws) (net:close ws) (list (string ws) (try (websocket:receive ws) (fn (e kind) kind))))"
    );
    let shown = websocket(&text);
    assert!(shown.starts_with("(\"#[closed websocket 127.0.0.1:") && shown.ends_with("\" :value)"), "{shown}");
    assert_eq!(played.join().unwrap()[1..], ["close 1000"]);
}

#[test]
fn a_failed_handshake_or_a_broken_frame_is_a_system_error() {
    let cases: [(Reply, Play, &str, &str); 5] = [
        (
            |_| format!("HTTP/1.1 101 Switching Protocols\r\nx-pad: {}\r\n\r\n", "a".repeat(65_492)),
            |_| Vec::new(),
            "(websocket:connect URL)",
            ": a head past 65,536 bytes",
        ),
        (
            |_| "HTTP/1.1 404 Not Found\r\n\r\n".to_owned(),
            |_| Vec::new(),
            "(websocket:connect URL)",
            ": the server answered HTTP/1.1 404 Not Found",
        ),
        (
            |_| "HTTP/1.1 101 Switching Protocols\r\nSec-WebSocket-Accept: wrong\r\n\r\n".to_owned(),
            |_| Vec::new(),
            "(websocket:connect URL)",
            ": the server did not accept the handshake",
        ),
        (
            agreed,
            |stream| {
                stream.write_all(&[0x82, 10, 1, 2, 3]).unwrap();
                Vec::new()
            },
            "(websocket:receive (websocket:connect URL))",
            ": the connection ended inside a frame",
        ),
        (
            agreed,
            |stream| {
                sent(stream, 0x83, b"");
                Vec::new()
            },
            "(websocket:receive (websocket:connect URL))",
            ": a frame of unknown kind 3",
        ),
    ];
    for (reply, play, call, ending) in cases {
        let (port, _) = serving(reply, play);
        let call = call.replace("URL", &format!("\"ws://127.0.0.1:{port}/\""));
        let shown = websocket(&format!("(try {call} (fn (e kind) (list kind (get e :message))))"));
        assert!(shown.starts_with("(:system \"cannot "), "{shown}");
        assert!(shown.ends_with(&format!("{ending}\")")), "{shown}");
    }
    let (port, _) = serving(agreed, |stream| {
        sent(stream, 0x81, &[255]);
        Vec::new()
    });
    let bad = format!("(websocket:receive (websocket:connect \"ws://127.0.0.1:{port}/\"))");
    assert_eq!(websocket(&bad), "3:1: not valid UTF-8: [255]");
}

#[test]
fn a_websocket_url_is_ws_or_wss() {
    assert_eq!(
        websocket("(websocket:connect \"http://127.0.0.1/\")"),
        "3:1: not a ws or wss URL: \"http://127.0.0.1/\""
    );
    assert_eq!(kind("(websocket:connect \"http://127.0.0.1/\")"), ":value");
    assert_eq!(kind("(websocket:connect 'ws)"), ":type");
    assert_eq!(kind("(websocket:send (net:udp \"127.0.0.1\" 0) \"x\")"), ":type");
}

#[test]
fn a_stop_ends_a_wait_for_a_message_however_often_pings_arrive() {
    let (port, _) = serving(agreed, |stream| {
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(5) && stream.write_all(&[0x89, 0]).is_ok() {
            thread::sleep(Duration::from_millis(50));
        }
        Vec::new()
    });
    let mut interpreter = interpreter();
    let flag = interpreter.stop_flag();
    let started = Instant::now();
    let text =
        format!("(require (ashly websocket))\n(websocket:receive (websocket:connect \"ws://127.0.0.1:{port}/\"))");
    let shown = thread::scope(|scope| {
        scope.spawn(move || {
            thread::sleep(Duration::from_millis(300));
            flag.store(true, Ordering::Relaxed);
        });
        shown(interpreter.load(&text))
    });
    assert!(shown.ends_with(": stopped"), "{shown}");
    assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
}

#[test]
fn a_stop_ends_a_wait_for_a_message() {
    let (port, _) = serving(agreed, |stream| {
        thread::sleep(Duration::from_secs(3));
        closes(stream)
    });
    let mut interpreter = interpreter();
    let flag = interpreter.stop_flag();
    let started = Instant::now();
    let text =
        format!("(require (ashly websocket))\n(websocket:receive (websocket:connect \"ws://127.0.0.1:{port}/\"))");
    let shown = thread::scope(|scope| {
        scope.spawn(move || {
            thread::sleep(Duration::from_millis(300));
            flag.store(true, Ordering::Relaxed);
        });
        shown(interpreter.load(&text))
    });
    assert!(shown.ends_with(": stopped"), "{shown}");
    assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
}

#[cfg(feature = "tls")]
#[test]
fn a_wss_url_goes_through_tls() {
    use std::sync::Arc;

    use rustls::pki_types::pem::PemObject;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer};

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let chain = CertificateDer::pem_slice_iter(include_bytes!("files/tls/localhost.pem"));
    let chain = chain.collect::<Result<Vec<_>, _>>().unwrap();
    let key = PrivateKeyDer::from_pem_slice(include_bytes!("files/tls/localhost-key.pem")).unwrap();
    let provider = rustls::crypto::aws_lc_rs::default_provider();
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(chain, key)
        .unwrap();
    let played = thread::spawn(move || {
        let tcp = accepted(&listener).unwrap();
        let connection = rustls::ServerConnection::new(Arc::new(config)).unwrap();
        let mut stream = rustls::StreamOwned::new(connection, tcp);
        answering(&mut stream, agreed, closes)
    });
    let text = format!(
        "(let ((ws (websocket:connect \"wss://localhost:{port}/\"))) (websocket:send ws \"secret\") (websocket:receive ws))"
    );
    assert_eq!(websocket(&text), "\"secret\"");
    let seen = played.join().unwrap();
    assert!(seen[0].contains(&format!("\r\nhost: localhost:{port}\r\n")), "{}", seen[0]);
    assert_eq!(seen[1..], ["close 1000"]);
}

#[test]
fn a_method_for_a_vector_of_any_values_is_never_the_one_a_websocket_runs() {
    let (port, played) = serving(agreed, closes);
    let text = format!(
        "(method kind ([x (vector :any)]) 'vector) (method kind ([x :websocket]) 'websocket)
         (let ((ws (websocket:connect \"ws://127.0.0.1:{port}/\"))) (map 'kind (list [a] ws [b] ws)))"
    );
    assert_eq!(websocket(&text), "(vector websocket vector websocket)");
    played.join().unwrap();
}
