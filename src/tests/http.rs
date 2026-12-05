use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use super::load;

type Seen = Arc<Mutex<Vec<String>>>;

fn http(text: &str) -> String {
    load(&format!("(require (ashly http))\n{text}"))
}

fn kind(call: &str) -> String {
    http(&format!("(try {call} (fn (e kind) kind))"))
}

fn request_of(stream: &mut TcpStream) -> String {
    let mut seen = Vec::new();
    let mut byte = [0];
    while !seen.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|read| read == 1) {
        seen.push(byte[0]);
    }
    let head = String::from_utf8_lossy(&seen).to_lowercase();
    if let Some(length) = head.lines().find_map(|line| line.strip_prefix("content-length: ")) {
        let mut body = vec![0; length.trim().parse().unwrap()];
        stream.read_exact(&mut body).unwrap();
        seen.extend(body);
    } else if head.contains("transfer-encoding: chunked") {
        while !seen.ends_with(b"\r\n0\r\n\r\n") && stream.read(&mut byte).is_ok_and(|read| read == 1) {
            seen.push(byte[0]);
        }
    }
    String::from_utf8_lossy(&seen).into_owned()
}

fn serving(replies: Vec<&'static str>) -> (u16, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Seen::default();
    let kept = Arc::clone(&seen);
    thread::spawn(move || {
        for reply in replies {
            let Ok((mut stream, _)) = listener.accept() else { return };
            let request = request_of(&mut stream);
            kept.lock().unwrap().push(request);
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    (port, seen)
}

const OK: &str = "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nSet-Cookie: a=1\r\nVia: one\r\nset-cookie: b=2\r\nVIA: two\r\nContent-Length: 12\r\n\r\nhello\nworld!";

#[test]
fn a_request_gives_the_status_headers_and_a_body_read_as_it_is_asked_for() {
    let (port, _) = serving(vec![OK, OK, OK]);
    let response = format!("(http:request \"http://127.0.0.1:{port}/\")");
    assert_eq!(
        http(&format!("(let ((r {response})) (list (get r :status) (get r :headers) (http:text r)))")),
        "(200 {\"content-type\" \"text/plain\" \"set-cookie\" (\"a=1\" \"b=2\") \"via\" \"one, two\" \"content-length\" \"12\"} \"hello\nworld!\")"
    );
    assert_eq!(http(&format!("(collect (http:lines {response}))")), "(\"hello\" \"world!\")");
    assert_eq!(
        http(&format!("(collect (get {response} :body))")),
        "([:uint8 104 101 108 108 111 10 119 111 114 108 100 33])"
    );
}

#[test]
fn a_request_writes_its_method_target_and_headers_with_defaults_the_script_may_replace() {
    let (port, seen) = serving(vec![OK, OK, OK]);
    let base = format!("http://127.0.0.1:{port}");
    http(&format!("(http:request \"{base}/a b/c?q=1 2&r\" :headers {{\"X-One\" 1 :user-agent \"me\"}})"));
    http(&format!("(http:request \"{base}\" :method \"POST\" :body \"h\u{e9}\")"));
    http(&format!("(http:request \"{base}/up\" :method \"PUT\" :body (stream '(\"ab\" [:uint8 99] \"\")))"));
    let seen = seen.lock().unwrap();
    assert_eq!(
        seen[0],
        format!(
            "GET /a%20b/c?q=1%202&r HTTP/1.1\r\nx-one: 1\r\nuser-agent: me\r\nhost: 127.0.0.1:{port}\r\naccept-encoding: identity\r\nconnection: close\r\n\r\n"
        )
    );
    assert!(seen[1].starts_with("POST / HTTP/1.1\r\n"), "{}", seen[1]);
    assert!(seen[1].ends_with("content-length: 3\r\n\r\nh\u{e9}"), "{}", seen[1]);
    assert!(seen[2].ends_with("transfer-encoding: chunked\r\n\r\n2\r\nab\r\n1\r\nc\r\n0\r\n\r\n"), "{}", seen[2]);
}

#[test]
fn a_body_comes_in_chunks_until_close_or_not_at_all() {
    let chunked = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n6;ext=1\r\nhello\n\r\n1\r\nw\r\n5\r\norld!\r\n0\r\nTrailer: x\r\n\r\n";
    let closing = "HTTP/1.1 200 OK\r\n\r\nuntil\r\nclose";
    let none = "HTTP/1.1 204 No Content\r\nContent-Length: 0\r\n\r\n";
    let (port, _) = serving(vec![chunked, chunked, closing, none, OK]);
    let response = format!("(http:request \"http://127.0.0.1:{port}/\")");
    assert_eq!(http(&format!("(http:text {response})")), "\"hello\nworld!\"");
    assert_eq!(http(&format!("(collect (http:lines {response}))")), "(\"hello\" \"world!\")");
    assert_eq!(http(&format!("(collect (http:lines {response}))")), "(\"until\" \"close\")");
    assert_eq!(http(&format!("(collect (get {response} :body))")), "()");
    let head = format!("(collect (get (http:request \"http://127.0.0.1:{port}/\" :method \"HEAD\") :body))");
    assert_eq!(http(&head), "()");
}

#[test]
fn redirects_are_followed_for_get_and_head_ten_at_most() {
    let moved = "HTTP/1.1 302 Found\r\nLocation: /next\r\nContent-Length: 0\r\n\r\n";
    let (port, seen) = serving(vec![moved, OK]);
    assert_eq!(http(&format!("(http:text (http:request \"http://127.0.0.1:{port}/first\"))")), "\"hello\nworld!\"");
    assert!(seen.lock().unwrap()[1].starts_with("GET /next HTTP/1.1"));
    let (port, _) = serving(vec![moved]);
    assert_eq!(http(&format!("(get (http:request \"http://127.0.0.1:{port}/\" :method \"POST\") :status)")), "302");
    let (port, seen) = serving(vec![moved; 11]);
    assert_eq!(http(&format!("(get (http:request \"http://127.0.0.1:{port}/\") :status)")), "302");
    assert_eq!(seen.lock().unwrap().len(), 11);
}

#[test]
fn a_failure_to_reach_the_server_or_read_its_answer_is_a_system_error() {
    let short = "HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nabc";
    let garbled = "SMTP ready\r\n\r\n";
    let (port, _) = serving(vec![short, garbled, short]);
    let call = format!("(http:text (http:request \"http://127.0.0.1:{port}/\"))");
    assert!(http(&call).ends_with(": the body ended early"), "{}", http(&call));
    let call = format!("(http:request \"http://127.0.0.1:{port}/\")");
    assert!(http(&call).ends_with(": not an HTTP response: \"SMTP ready\""), "{}", http(&call));
    assert_eq!(kind(&format!("(http:text (http:request \"http://127.0.0.1:{port}/\"))")), ":system");
    assert_eq!(http("(http:request \"ftp://127.0.0.1/\")"), "2:1: not an http or https URL: \"ftp://127.0.0.1/\"");
    assert_eq!(kind("(http:request \"ftp://127.0.0.1/\")"), ":value");
}

#[test]
fn a_timeout_ends_a_wait_for_the_server() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        let held = listener.accept();
        thread::sleep(Duration::from_secs(3));
        drop(held);
    });
    let started = Instant::now();
    let call = format!("(http:request \"http://127.0.0.1:{port}/\" :timeout 0.2)");
    assert!(http(&call).ends_with(": timed out"), "{}", http(&call));
    assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
}

#[cfg(feature = "tls")]
#[test]
fn an_https_url_goes_through_tls_to_a_server_the_system_trusts() {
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
    thread::spawn(move || {
        let Ok((mut tcp, _)) = listener.accept() else { return };
        let mut connection = rustls::ServerConnection::new(Arc::new(config)).unwrap();
        let mut stream = rustls::Stream::new(&mut connection, &mut tcp);
        let mut seen = Vec::new();
        let mut byte = [0];
        while !seen.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|read| read == 1) {
            seen.push(byte[0]);
        }
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nsecret");
        let _ = stream.flush();
        connection.send_close_notify();
        let _ = connection.complete_io(&mut tcp);
    });
    assert_eq!(http(&format!("(http:text (http:request \"https://localhost:{port}/\"))")), "\"secret\"");
}
