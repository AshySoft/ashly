use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use super::load;
use super::net::{accepted, dialed, raw};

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

fn serving<S: AsRef<str> + Send + 'static>(replies: Vec<S>) -> (u16, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Seen::default();
    let kept = Arc::clone(&seen);
    thread::spawn(move || {
        for reply in replies {
            let Ok(mut stream) = accepted(&listener) else { return };
            let request = request_of(&mut stream);
            kept.lock().unwrap().push(request);
            let _ = stream.write_all(reply.as_ref().as_bytes());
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
    assert_eq!(http(&format!("(collect (get {response} :body))")), "([104 101 108 108 111 10 119 111 114 108 100 33])");
}

#[test]
fn a_request_writes_its_method_target_and_headers_with_defaults_the_script_may_replace() {
    let (port, seen) = serving(vec![OK, OK, OK]);
    let base = format!("http://127.0.0.1:{port}");
    http(&format!("(http:request \"{base}/a b/c?q=1 2&r\" :headers {{\"X-One\" 1 :user-agent \"me\"}})"));
    http(&format!("(http:request \"{base}\" :method \"POST\" :body \"h\u{e9}\")"));
    http(&format!("(http:request \"{base}/up\" :method \"PUT\" :body (stream (list \"ab\" (vector :uint8 99) \"\")))"));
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
fn a_body_streams_item_that_is_no_bytes_is_a_type_error_and_never_ends_the_body() {
    let (port, seen) = serving(vec![OK; 4]);
    let put = |body: &str| {
        format!("(http:request \"http://127.0.0.1:{port}/\" :method \"PUT\" :body (stream (list {body})))")
    };
    for item in ["(list 1 2)", "()", "5"] {
        assert_eq!(kind(&put(&format!("\"a\" {item} \"b\""))), ":type", "{item}");
    }
    http(&put("\"whole\""));
    let seen = seen.lock().unwrap();
    for cut in &seen[..3] {
        assert!(cut.ends_with("\r\n\r\n1\r\na\r\n"), "{cut}");
    }
    assert!(seen[3].ends_with("\r\n\r\n5\r\nwhole\r\n0\r\n\r\n"), "{}", seen[3]);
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
fn a_redirect_to_another_host_is_followed_without_authorization_and_cookie() {
    let (far, far_seen) = serving(vec![OK, OK]);
    let away: &'static str = Box::leak(
        format!("HTTP/1.1 302 Found\r\nLocation: http://localhost:{far}/next\r\nContent-Length: 0\r\n\r\n")
            .into_boxed_str(),
    );
    let moved = "HTTP/1.1 302 Found\r\nLocation: /next\r\nContent-Length: 0\r\n\r\n";
    let (near, near_seen) = serving(vec![away, moved, OK]);
    let headers = "{\"Authorization\" \"Bearer SECRET\" :cookie \"sid=SECRET\" \"x-other\" \"kept\"}";
    let call = format!("(get (http:request \"http://127.0.0.1:{near}/first\" :headers {headers}) :status)");
    assert_eq!(http(&call), "200");
    assert_eq!(http(&call), "200");
    let near_seen = near_seen.lock().unwrap();
    let far_seen = far_seen.lock().unwrap();
    assert!(near_seen[0].contains("authorization: Bearer SECRET\r\ncookie: sid=SECRET\r\n"), "{}", near_seen[0]);
    assert!(!far_seen[0].contains("SECRET") && far_seen[0].contains("x-other: kept"), "{}", far_seen[0]);
    assert!(near_seen[2].starts_with("GET /next ") && near_seen[2].contains("cookie: sid=SECRET"), "{}", near_seen[2]);
}

#[test]
fn a_failure_to_reach_the_server_or_read_its_answer_is_a_system_error() {
    let short = "HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nabc";
    let garbled = "SMTP ready\r\n\r\n";
    let signed = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n+1\r\nz\r\n0\r\n\r\n";
    let (port, _) = serving(vec![signed]);
    let call = format!("(http:text (http:request \"http://127.0.0.1:{port}/\"))");
    assert!(http(&call).ends_with(": not a chunk size: +1"), "{}", http(&call));
    let (port, _) = serving(vec![short, garbled, short]);
    let call = format!("(http:text (http:request \"http://127.0.0.1:{port}/\"))");
    assert!(http(&call).ends_with(": the body ended early"), "{}", http(&call));
    let call = format!("(http:request \"http://127.0.0.1:{port}/\")");
    assert!(http(&call).ends_with(": not an HTTP response: \"SMTP ready\""), "{}", http(&call));
    assert_eq!(kind(&format!("(http:text (http:request \"http://127.0.0.1:{port}/\"))")), ":system");
    assert_eq!(http("(http:request \"ftp://127.0.0.1/\")"), "2:1: not an http or https URL: \"ftp://127.0.0.1/\"");
    assert_eq!(kind("(http:request \"ftp://127.0.0.1/\")"), ":value");
}

fn padded(start: &str, filler: char, end: &str, total: usize) -> String {
    format!("{start}{}{end}", filler.to_string().repeat(total - start.len() - end.len()))
}

const CHUNKED: &str = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n";

#[test]
fn a_head_chunk_line_or_trailers_past_65_536_bytes_is_not_an_http_response() {
    let head = |total| padded("HTTP/1.1 200 OK\r\nx-pad: ", 'a', "\r\nContent-Length: 1\r\n\r\nz", total + 1);
    let size = |total| format!("{CHUNKED}{}z\r\n0\r\n\r\n", padded("", '0', "1\r\n", total));
    let ending = |total| format!("{CHUNKED}1\r\nz{}0\r\n\r\n", padded("", 'x', "\r\n", total));
    let trailers = |total| format!("{CHUNKED}1\r\nz\r\n0\r\n{}", padded("t: ", 'a', "\r\n\r\n", total));
    let cases: [(&dyn Fn(usize) -> String, &str); 4] =
        [(&head, "a head"), (&size, "a chunk size line"), (&ending, "a line ending a chunk"), (&trailers, "trailers")];
    for (reply, part) in cases {
        let (port, _) = serving(vec![reply(65_536), reply(65_537)]);
        let call = format!(
            "(try (http:text (http:request \"http://127.0.0.1:{port}/\")) (fn (e kind) (list kind (get e :message))))"
        );
        assert_eq!(http(&call), "\"z\"", "{part}");
        assert_eq!(http(&call), format!("(:system \"not an HTTP response: {part} past 65,536 bytes\")"));
    }
}

#[test]
fn a_header_or_method_holding_a_line_break_or_nul_is_refused_before_anything_is_sent() {
    let (port, seen) = serving(vec![OK]);
    let url = format!("\"http://127.0.0.1:{port}/\"");
    let breaking = "(string \"a\" (character 13) (character 10) \"x-injected: yes\")";
    for (call, shown) in [
        (
            format!("(http:request {url} :headers {{\"X-Note\" {breaking}}})"),
            "not a header: (\"x-note\" \"a\\u000d\\nx-injected: yes\")",
        ),
        (
            format!("(http:request {url} :headers (list (list (string \"x\" (character 0)) 1)))"),
            "not a header: (\"x\\u0000\" \"1\")",
        ),
        (format!("(http:request {url} :headers {{:x-line (character 10)}})"), "not a header: (\"x-line\" \"\\n\")"),
        (format!("(http:request {url} :method {breaking})"), "not a method: \"a\\u000d\\nx-injected: yes\""),
    ] {
        assert_eq!(
            http(&format!("(try {call} (fn (e kind) (list kind (get e :message))))")),
            format!("(:value \"{}\")", shown.replace('\\', "\\\\").replace('"', "\\\""))
        );
    }
    assert!(seen.lock().unwrap().is_empty());
    assert_eq!(
        http(&format!("(get (http:request {url} :headers {{\"x-tab\" (string \"a\" (character 9) \"b\")}}) :status)")),
        "200"
    );
}

#[test]
fn a_timeout_ends_a_wait_for_the_server() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        let held = accepted(&listener);
        thread::sleep(Duration::from_secs(3));
        drop(held);
    });
    let started = Instant::now();
    let call = format!("(http:request \"http://127.0.0.1:{port}/\" :timeout 0.2)");
    assert!(http(&call).ends_with(": timed out"), "{}", http(&call));
    assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
}

#[test]
fn lines_are_read_across_the_chunks_they_are_cut_into_to_the_bodys_end() {
    let lines =
        |chunks| http(&format!("(collect (http:lines {{:body (stream (list {chunks}))}}))").replace("CR", "\r"));
    assert_eq!(lines("\"a\" \"\" \"bCR\" \"\nc\n\nd\n\""), "(\"ab\" \"c\" \"\" \"d\")");
    assert_eq!(lines("\"a\nb\" (vector :uint8 99 13)"), "(\"a\" \"bc\\u000d\")");
    assert_eq!(lines(""), "()");
}

#[test]
fn a_line_that_is_not_text_is_an_error_and_the_next_line_follows_it() {
    let text = "(let ((lines (http:lines {:body (stream (list \"ok\n\" (vector :uint8 255 10) \"next\n\"))})))
                  (list (next lines) (try (next lines) (fn (e _) :refused)) (next lines)))";
    assert_eq!(http(text), "(\"ok\" :refused \"next\")");
}

#[test]
fn a_line_a_timeout_cuts_short_is_whole_once_asked_for_again() {
    let (port, _) = raw(|stream| {
        request_of(stream);
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\n\r\nfirst\nse");
        thread::sleep(Duration::from_millis(500));
        let _ = stream.write_all(b"cond\nlast");
    });
    let text = format!(
        "(let ((lines (http:lines (http:request \"http://127.0.0.1:{port}/\" :timeout 0.2))) (late false) (got ()))
           (while (< (length got) 3)
             (let ((line (try (next lines) (fn (e _) (set late true) :late))))
               (if (= line :late) () (set got (append got line)))))
           (list late got))"
    );
    assert_eq!(http(&text), "(true (\"first\" \"second\" \"last\"))");
}

#[test]
fn a_timeout_ends_a_head_or_trailers_however_steadily_they_arrive() {
    let head = super::net::trickling(b"HTTP/1.1 200 OK\r\n", b"x");
    let trailers = super::net::trickling(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1\r\nz\r\n0\r\n", b"t");
    for (port, call) in
        [(head, "(http:request URL :timeout 0.3)"), (trailers, "(http:text (http:request URL :timeout 0.3))")]
    {
        let started = Instant::now();
        let shown = http(&call.replace("URL", &format!("\"http://127.0.0.1:{port}/\"")));
        assert!(shown.ends_with(": timed out"), "{shown}");
        assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
    }
}

#[cfg(feature = "tls")]
pub(super) fn tls_server() -> rustls::ServerConfig {
    use rustls::pki_types::pem::PemObject;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer};

    let chain = CertificateDer::pem_slice_iter(include_bytes!("files/tls/localhost.pem"));
    let chain = chain.collect::<Result<Vec<_>, _>>().unwrap();
    let key = PrivateKeyDer::from_pem_slice(include_bytes!("files/tls/localhost-key.pem")).unwrap();
    let provider = rustls::crypto::aws_lc_rs::default_provider();
    rustls::ServerConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(chain, key)
        .unwrap()
}

#[cfg(feature = "tls")]
#[test]
fn a_timeout_ends_a_wait_for_a_tls_record_however_steadily_its_bytes_arrive() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let config = tls_server();
    thread::spawn(move || {
        let Ok(mut tcp) = accepted(&listener) else { return };
        let mut connection = rustls::ServerConnection::new(Arc::new(config)).unwrap();
        let mut stream = rustls::Stream::new(&mut connection, &mut tcp);
        let mut seen = Vec::new();
        let mut byte = [0];
        while !seen.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|read| read == 1) {
            seen.push(byte[0]);
        }
        let answer = format!("HTTP/1.1 200 OK\r\nx-pad: {}\r\nContent-Length: 0\r\n\r\n", "a".repeat(100));
        connection.writer().write_all(answer.as_bytes()).unwrap();
        let mut record = Vec::new();
        while connection.wants_write() {
            connection.write_tls(&mut record).unwrap();
        }
        for byte in record {
            if tcp.write_all(&[byte]).is_err() {
                return;
            }
            thread::sleep(Duration::from_millis(50));
        }
    });
    let started = Instant::now();
    let shown = http(&format!("(http:request \"https://localhost:{port}/\" :timeout 0.3)"));
    assert!(shown.ends_with(": timed out"), "{shown}");
    assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
}

#[cfg(feature = "tls")]
#[test]
fn a_timeout_ends_a_head_however_steadily_its_tls_records_arrive() {
    let (port, _) = super::tls::serve(tls_server(), |connection, tcp| {
        let mut stream = rustls::Stream::new(connection, tcp);
        while stream.write_all(b"x").and_then(|()| stream.flush()).is_ok() {
            thread::sleep(Duration::from_millis(50));
        }
    });
    let started = Instant::now();
    let shown = http(&format!("(http:request \"https://localhost:{port}/\" :timeout 0.3)"));
    assert!(shown.ends_with(": timed out"), "{shown}");
    assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
}

#[cfg(feature = "tls")]
#[test]
fn an_https_url_goes_through_tls_to_a_server_the_system_trusts() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let config = tls_server();
    thread::spawn(move || {
        let Ok(mut tcp) = accepted(&listener) else { return };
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

struct Server {
    port: u16,
    stop: Arc<std::sync::atomic::AtomicBool>,
    errors: Arc<Mutex<String>>,
    ended: thread::JoinHandle<String>,
}

fn server(handler: &str) -> Server {
    let text = format!(
        "(require (ashly http)) (require (ashly net))\n{handler}\n(let ((listener (net:listen \"127.0.0.1\" 0))) (print (get (net:local listener) :port)) (http:serve listener 'handle))"
    );
    let errors = Arc::new(Mutex::new(String::new()));
    let printed = Arc::clone(&errors);
    let (sender, receiver) = std::sync::mpsc::channel();
    let (told, heard) = std::sync::mpsc::channel();
    let ended = thread::spawn(move || {
        let mut interpreter = super::interpreter();
        interpreter.print_errors(move |piece| printed.lock().unwrap().push_str(piece));
        let mut line = String::new();
        interpreter.print(move |piece| {
            line.push_str(piece);
            if let Some(port) = line.strip_suffix('\n') {
                drop(told.send(port.replace('_', "")));
            }
        });
        sender.send(interpreter.stop_flag()).unwrap();
        super::shown(interpreter.load(&text))
    });
    let stop = receiver.recv().unwrap();
    let port = heard.recv_timeout(Duration::from_secs(5)).expect("the server tells its port").parse().unwrap();
    Server { port, stop, errors, ended }
}

impl Server {
    fn ask(&self, request: &str) -> String {
        let mut stream = dialed(self.port);
        stream.write_all(request.as_bytes()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        answer
    }

    fn stopped(self) -> (String, String) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let ended = self.ended.join().unwrap();
        (ended, self.errors.lock().unwrap().clone())
    }
}

fn without_date(answer: &str) -> String {
    answer.lines().filter(|line| !line.starts_with("date: ")).collect::<Vec<_>>().join("\n")
}

const HANDLER: &str = "(fn handle (request)
  (case (get request :path)
    (\"/\" {:headers {\"Content-Type\" \"text/plain\"} :body (string (get request :method) \" \" (get request :fields))})
    (\"/echo\" {:status 201 :body (string \"got \" (http:text request))})
    (\"/stream\" {:body (stream (list \"a\" \"\" (vector :uint8 98)))}) (\"/mixed\" {:body (stream (list \"a\" () \"b\"))})
    (\"/fail\" (error \"boom\"))
    (\"/odd\" 42)
    (\"/header\" {:headers {\"location\" (string \"/next?from=\" (nth (first (get request :fields)) 1))}})
    (\"/body\" {:body 'ok})))";

#[test]
fn serve_answers_a_connection_as_soon_as_it_arrives() {
    let server = server(HANDLER);
    let mut took: Vec<Duration> = (0..21)
        .map(|_| {
            let started = Instant::now();
            server.ask("GET / HTTP/1.1\r\n\r\n");
            started.elapsed()
        })
        .collect();
    took.sort();
    assert!(took[5] < Duration::from_millis(5), "{took:?}");
    server.stopped();
}

#[test]
fn serve_answers_each_request_with_what_the_handler_gives() {
    let server = server(HANDLER);
    let answer = server.ask("GET /?a=1&b=x+y HTTP/1.1\r\nHost: here\r\n\r\n");
    assert!(answer.contains("\r\ndate: "), "{answer}");
    assert_eq!(
        without_date(&answer),
        "HTTP/1.1 200 OK\ncontent-type: text/plain\nconnection: close\ncontent-length: 27\n\nGET ((\"a\" \"1\") (\"b\" \"x y\"))"
    );
    let posted = server.ask("POST /echo HTTP/1.1\r\nContent-Length: 4\r\n\r\nping");
    assert!(posted.starts_with("HTTP/1.1 201 Created\r\n") && posted.ends_with("\r\n\r\ngot ping"), "{posted}");
    let chunked =
        server.ask("POST /echo HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n2\r\npi\r\n2\r\nng\r\n0\r\n\r\n");
    assert!(chunked.ends_with("\r\n\r\ngot ping"), "{chunked}");
    let streamed = server.ask("GET /stream HTTP/1.1\r\n\r\n");
    assert!(
        streamed.contains("\r\ntransfer-encoding: chunked\r\n")
            && streamed.ends_with("\r\n\r\n1\r\na\r\n1\r\nb\r\n0\r\n\r\n"),
        "{streamed}"
    );
    let mixed = server.ask("GET /mixed HTTP/1.1\r\n\r\n");
    assert!(mixed.ends_with("\r\n\r\n1\r\na\r\n"), "{mixed}");
    let head = server.ask("HEAD / HTTP/1.1\r\n\r\n");
    assert!(head.ends_with("content-length: 7\r\n\r\n"), "{head}");
    let (ended, errors) = server.stopped();
    assert!(ended.ends_with(": stopped"), "{ended}");
    assert_eq!(errors, "");
}

#[test]
fn serve_answers_400_for_a_head_past_65_536_bytes_and_a_chunk_line_past_it_fails_the_handler() {
    let server = server(HANDLER);
    let at = padded("GET / HTTP/1.1\r\nx-pad: ", 'a', "\r\n\r\n", 65_536);
    assert!(server.ask(&at).starts_with("HTTP/1.1 200 OK\r\n"));
    for past in ["a".repeat(65_536), padded("GET / HTTP/1.1\r\nx-pad: ", 'a', "", 65_536)] {
        assert!(server.ask(&past).starts_with("HTTP/1.1 400 Bad Request\r\n"));
    }
    let chunked = format!("POST /echo HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n{}", "1".repeat(65_536));
    assert!(server.ask(&chunked).starts_with("HTTP/1.1 500 Internal Server Error\r\n"));
    let (_, errors) = server.stopped();
    assert!(errors.ends_with(": not an HTTP request: a chunk size line past 65,536 bytes\n"), "{errors}");
}

#[test]
fn serve_takes_an_open_listener_and_closes_it_however_it_ends() {
    let given = "(http:serve \"127.0.0.1\" 'handle)";
    assert!(http(given).contains(": not of type :listener: \"127.0.0.1\""), "{}", http(given));
    assert_eq!(kind(given), ":type");
    let old = "(http:serve \"127.0.0.1\" 8080 'handle)";
    assert!(http(old).contains(": wrong number of arguments: http:serve"), "{}", http(old));
    let mut interpreter = super::interpreter();
    let (told, heard) = std::sync::mpsc::channel();
    let mut line = String::new();
    interpreter.print(move |piece| {
        line.push_str(piece);
        while let Some(end) = line.find('\n') {
            drop(told.send(line[..end].to_owned()));
            line.drain(..=end);
        }
    });
    let flag = interpreter.stop_flag();
    let text = "(require (ashly http)) (require (ashly net))
                (let ((listener (net:listen \"127.0.0.1\" 0)))
                  (defer (print (string listener)))
                  (print \"serving\")
                  (http:serve listener 'handle))";
    let (shown, (serving, closed)) = thread::scope(|scope| {
        let stopper = scope.spawn(move || {
            let serving = heard.recv_timeout(Duration::from_secs(10));
            flag.store(true, std::sync::atomic::Ordering::Relaxed);
            (serving, heard.recv_timeout(Duration::from_secs(10)))
        });
        let shown = super::shown(interpreter.load(text));
        (shown, stopper.join().unwrap())
    });
    assert!(shown.ends_with(": stopped"), "{shown}");
    assert_eq!(serving.as_deref(), Ok("serving"));
    assert!(closed.as_deref().is_ok_and(|line| line.starts_with("#[closed listener 127.0.0.1:")), "{closed:?}");
}

#[test]
fn a_stop_ends_the_server_however_steadily_a_clients_head_arrives() {
    let server = server(HANDLER);
    let port = server.port;
    thread::spawn(move || {
        let mut stream = dialed(port);
        let mut sent = stream.write_all(b"GET / HTTP/1.1\r\n");
        while sent.is_ok() {
            thread::sleep(Duration::from_millis(50));
            sent = stream.write_all(b"x");
        }
    });
    thread::sleep(Duration::from_millis(300));
    let started = Instant::now();
    let (ended, _) = server.stopped();
    assert!(ended.ends_with(": stopped"), "{ended}");
    assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
}

#[test]
fn serve_answers_500_for_a_handler_that_fails_and_400_for_a_request_that_is_not_http() {
    let server = server(HANDLER);
    for path in ["/fail", "/odd"] {
        let answer = server.ask(&format!("GET {path} HTTP/1.1\r\n\r\n"));
        assert!(answer.starts_with("HTTP/1.1 500 Internal Server Error\r\n"), "{answer}");
        assert!(answer.ends_with("content-length: 0\r\n\r\n"), "{answer}");
    }
    let answer = server.ask("garbage\r\n\r\n");
    assert!(answer.starts_with("HTTP/1.1 400 Bad Request\r\n"), "{answer}");
    assert!(server.ask("GET / HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 200 OK"));
    for path in ["/header?x=%0d%0aset-cookie:%20sid%3dattacker", "/body"] {
        let answer = server.ask(&format!("GET {path} HTTP/1.1\r\n\r\n"));
        assert!(answer.starts_with("HTTP/1.1 500 Internal Server Error\r\n"), "{answer}");
        assert!(!answer.contains("set-cookie"), "{answer}");
    }
    let (_, errors) = server.stopped();
    let lines: Vec<&str> = errors.lines().collect();
    assert_eq!(lines[..2], ["7:14: boom", "11:87: not a response: 42"]);
    assert!(
        lines[2].ends_with(": not a header: (\"location\" \"/next?from=\\u000d\\nset-cookie: sid=attacker\")"),
        "{errors}"
    );
    assert_eq!(lines.len(), 4, "{errors}");
}
