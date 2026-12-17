use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use super::{interpreter, load, shown};

fn net(text: &str) -> String {
    load(&format!("(require (ashly net))\n{text}"))
}

fn kind(call: &str) -> String {
    net(&format!("(try {call} (fn (e kind) kind))"))
}

const PAIR: &str = "(let ((server (net:listen \"127.0.0.1\" 0))
                         (client (net:connect \"127.0.0.1\" (get (net:local server) :port)))
                         (served (let ((port (get (net:local client) :port)))
                                   (block found
                                     (while true
                                       (let ((socket (net:accept server)))
                                         (if (= (get (net:peer socket) :port) port)
                                             (return found socket)
                                             (net:close socket))))))))";

#[test]
fn a_socket_writes_bytes_another_reads_and_reads_end_once_it_closes() {
    let text = format!(
        "{PAIR} (net:write client \"ping\") (net:write client (vector :uint8 33)) (net:close client)
           (let ((bytes ()) (piece (net:read served 10)))
             (while (not (empty? piece))
               (for (byte piece) (set bytes (append bytes byte)))
               (set piece (net:read served 10)))
             (list bytes (net:read served 10) (net:read served 10))))"
    );
    assert_eq!(net(&text), "((112 105 110 103 33) [] [])");
    let bounded = format!("{PAIR} (net:write client \"abcdef\") (list (net:read served 4) (net:read served 4)))");
    assert_eq!(net(&bounded), "([97 98 99 100] [101 102])");
    assert_eq!(net(&format!("{PAIR} (net:write client \"hi\"))")), "\"hi\"");
}

#[test]
fn lines_read_a_line_at_a_time_and_leave_the_rest_for_reads() {
    let text = format!(
        "{PAIR} (net:write client (string \"one\" (character 13) \"\\ntwo\\nrest\")) (net:close client) (let ((lines (net:lines served))) (list (next lines) (next lines) (net:read served 2) (collect lines))))"
    );
    assert_eq!(net(&text), "(\"one\" \"two\" [114 101] (\"st\"))");
    let bad = format!("{PAIR} (net:write client (vector :uint8 255 10)) (next (net:lines served)))");
    assert!(net(&bad).ends_with("not valid UTF-8: [255]"), "{}", net(&bad));
}

#[test]
fn a_handle_prints_its_type_and_addresses_and_compares_by_identity() {
    let text = format!(
        "{PAIR} (list (type server) (type served) (= served served) (= served client) (= (get (net:peer client) :port) (get (net:local server) :port)) (string server)))"
    );
    let shown = net(&text);
    assert!(shown.starts_with("(:listener :socket true false true \"#[listener 127.0.0.1:"), "{shown}");
    let closed = format!("{PAIR} (net:close client) (net:close client) (string client))");
    assert!(net(&closed).starts_with("\"#[closed socket 127.0.0.1:"), "{}", net(&closed));
    assert!(net(&format!("{PAIR} (put {{}} client 1))")).contains(": not a key: #[socket 127.0.0.1"));
}

#[test]
fn a_closed_handle_is_refused_by_all_but_close() {
    for call in ["(net:read client 1)", "(net:write client \"x\")", "(net:local client)", "(next (net:lines client))"] {
        let text = format!("{PAIR} (net:close client) {call})");
        assert!(net(&text).contains(": closed: #[closed socket 127.0.0.1:"), "{call} {}", net(&text));
        assert_eq!(kind(&format!("{PAIR} (net:close client) {call})")), ":value", "{call}");
    }
}

#[test]
fn hosts_ports_counts_and_handles_are_checked() {
    for (call, wanted, kind_wanted) in [
        ("(net:connect \"127.0.0.1\" 70000)", "not a port: 70_000", ":value"),
        ("(net:listen \"127.0.0.1\" -1)", "not a port: -1", ":value"),
        ("(net:connect 'local 80)", "not of type :string: local", ":type"),
        ("(net:read 3 1)", "not of type :socket: 3", ":type"),
        ("(net:accept (net:udp \"127.0.0.1\" 0))", "not of type :listener: #[udp 127.0.0.1:", ":type"),
        ("(net:close 3)", "not of type :socket, :listener, :udp or :websocket: 3", ":type"),
    ] {
        assert!(net(call).contains(wanted), "{call} {}", net(call));
        assert_eq!(kind(call), kind_wanted, "{call}");
    }
    let counted = format!("{PAIR} (net:read served 0))");
    assert!(net(&counted).ends_with("count below 1: 0"), "{}", net(&counted));
}

#[test]
fn a_failure_the_system_reports_names_what_failed() {
    let refused = "(net:connect \"127.0.0.1\" 1)";
    assert!(net(refused).contains(": cannot connect to 127.0.0.1:"), "{}", net(refused));
    assert_eq!(kind(refused), ":system");
    let unknown = "(net:lookup \"no-such-host.invalid\")";
    assert!(net(unknown).contains(": cannot look up no-such-host.invalid: "), "{}", net(unknown));
    assert_eq!(kind(unknown), ":system");
}

#[test]
fn udp_sends_packets_received_with_their_sender_and_cut_to_the_count() {
    let text = "(let ((a (net:udp \"127.0.0.1\" 0)) (b (net:udp \"127.0.0.1\" 0)) (port (get (net:local b) :port)))
                  (net:send a \"ping\" \"127.0.0.1\" port)
                  (net:send a (vector :uint8 1 2 3) \"127.0.0.1\" port)
                  (let ((first (net:receive b 2)) (second (net:receive b 10)))
                    (list (get first :data) (= (get first :port) (get (net:local a) :port)) (get first :host) (get second :data))))";
    assert_eq!(net(text), "([112 105] true \"127.0.0.1\" [1 2 3])");
}

#[test]
fn lookup_gives_a_hosts_addresses_once_each() {
    assert_eq!(net("(net:lookup \"127.0.0.1\")"), "(\"127.0.0.1\")");
    assert_eq!(net("(net:lookup \"::1\")"), "(\"::1\")");
}

fn stopped_past(text: &str, limit: Duration) -> String {
    let mut interpreter = interpreter();
    let flag = interpreter.stop_flag();
    let (done, finished) = std::sync::mpsc::channel::<()>();
    thread::scope(|scope| {
        scope.spawn(move || {
            if matches!(finished.recv_timeout(limit), Err(std::sync::mpsc::RecvTimeoutError::Timeout)) {
                flag.store(true, Ordering::Relaxed);
            }
        });
        let shown = shown(interpreter.load(&format!("(require (ashly net))\n{text}")));
        drop(done);
        shown
    })
}

fn stopped_after(text: &str) -> (String, Duration) {
    let mut interpreter = interpreter();
    let flag = interpreter.stop_flag();
    let started = Instant::now();
    let shown = thread::scope(|scope| {
        scope.spawn(move || {
            thread::sleep(Duration::from_millis(150));
            flag.store(true, Ordering::Relaxed);
        });
        shown(interpreter.load(&format!("(require (ashly net))\n{text}")))
    });
    (shown, started.elapsed())
}

#[test]
fn a_stop_ends_a_wait_on_the_network() {
    for text in [
        "(net:accept (net:listen \"127.0.0.1\" 0))",
        "(let ((server (net:listen \"127.0.0.1\" 0))) (defer (net:close server)) (net:read (net:connect \"127.0.0.1\" (get (net:local server) :port)) 1))",
        "(net:receive (net:udp \"127.0.0.1\" 0) 1)",
    ] {
        let (shown, took) = stopped_after(text);
        assert!(shown.ends_with(": stopped"), "{text} {shown}");
        assert!(took < Duration::from_secs(2), "{text} {took:?}");
    }
}

pub(crate) fn accepted(listener: &std::net::TcpListener) -> std::io::Result<std::net::TcpStream> {
    use std::io::ErrorKind;

    listener.set_nonblocking(true)?;
    let started = Instant::now();
    loop {
        match listener.accept() {
            Ok((stream, _)) => return stream.set_nonblocking(false).map(|()| stream),
            Err(error) if error.kind() == ErrorKind::WouldBlock && started.elapsed() < Duration::from_secs(30) => {
                thread::sleep(Duration::from_millis(1));
            }
            Err(error) => return Err(error),
        }
    }
}

pub(crate) fn raw<T: Send + 'static>(
    play: impl FnOnce(&mut std::net::TcpStream) -> T + Send + 'static,
) -> (u16, thread::JoinHandle<T>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    (port, thread::spawn(move || play(&mut accepted(&listener).unwrap())))
}

pub(crate) fn dialed(port: u16) -> std::net::TcpStream {
    use std::net::{SocketAddr, TcpStream};

    TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], port)), Duration::from_secs(30)).unwrap()
}

pub(crate) fn trickling(start: &'static [u8], each: &'static [u8]) -> u16 {
    use std::io::Write;
    use std::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        let Ok(mut stream) = accepted(&listener) else { return };
        let started = Instant::now();
        let mut sent = stream.write_all(start);
        while sent.is_ok() && started.elapsed() < Duration::from_secs(5) {
            thread::sleep(Duration::from_millis(50));
            sent = stream.write_all(each);
        }
    });
    port
}

#[test]
fn a_stop_ends_a_wait_for_a_line_however_steadily_its_bytes_arrive() {
    let port = trickling(b"", b"a");
    let (shown, took) = stopped_after(&format!("(call (net:lines (net:connect \"127.0.0.1\" {port})) false)"));
    assert!(shown.ends_with(": stopped"), "{shown}");
    assert!(took < Duration::from_secs(2), "{took:?}");
}

#[test]
fn a_handle_no_later_code_reads_is_closed_and_a_defer_keeps_one_open() {
    let unread = format!("{PAIR} (net:local client) (net:read served 1))");
    assert_eq!(stopped_past(&unread, Duration::from_secs(10)), "[]");
    let deferred = "(let ((server (net:listen \"127.0.0.1\" 0))) (defer (net:close server)) (type (net:connect \"127.0.0.1\" (get (net:local server) :port))))";
    assert_eq!(net(deferred), ":socket");
}

#[cfg(feature = "tls")]
pub(crate) fn authority() -> Vec<rustls::pki_types::CertificateDer<'static>> {
    use rustls::pki_types::pem::PemObject;
    let pem = include_bytes!("files/tls/authority.pem");
    rustls::pki_types::CertificateDer::pem_slice_iter(pem).collect::<Result<_, _>>().expect("the test authority reads")
}

#[cfg(feature = "tls")]
fn serving(certificate: &'static [u8], key: &'static [u8]) -> u16 {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;

    use rustls::pki_types::pem::PemObject;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer};

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let chain = CertificateDer::pem_slice_iter(certificate).collect::<Result<Vec<_>, _>>().unwrap();
    let key = PrivateKeyDer::from_pem_slice(key).unwrap();
    let provider = rustls::crypto::aws_lc_rs::default_provider();
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(chain, key)
        .unwrap();
    thread::spawn(move || {
        let Ok(mut tcp) = accepted(&listener) else { return };
        let mut connection = rustls::ServerConnection::new(Arc::new(config)).unwrap();
        let mut stream = rustls::Stream::new(&mut connection, &mut tcp);
        let mut asked = [0; 4];
        if stream.read_exact(&mut asked).is_ok() {
            let _ = stream.write_all(b"pong");
            let _ = stream.flush();
        }
        connection.send_close_notify();
        let _ = connection.complete_io(&mut tcp);
    });
    port
}

#[cfg(feature = "tls")]
const TRUSTED: (&[u8], &[u8]) =
    (include_bytes!("files/tls/localhost.pem"), include_bytes!("files/tls/localhost-key.pem"));

#[cfg(feature = "tls")]
#[test]
fn tls_encrypts_a_socket_whose_server_the_system_or_test_authority_trusts() {
    let port = serving(TRUSTED.0, TRUSTED.1);
    let text = format!(
        "(let ((socket (net:connect \"localhost\" {port}))) (list (= (net:tls socket) socket) (net:write socket \"ping\") (net:read socket 10) (net:read socket 10) (type socket)))"
    );
    assert_eq!(net(&text), "(true \"ping\" [112 111 110 103] [] :socket)");
    let again = serving(TRUSTED.0, TRUSTED.1);
    let twice = format!("(let ((socket (net:connect \"localhost\" {again}))) (net:tls socket) (net:tls socket))");
    assert!(net(&twice).contains(": already encrypted: #[socket "), "{}", net(&twice));
}

#[cfg(feature = "tls")]
#[test]
fn tls_refuses_a_server_no_authority_vouches_for_or_one_named_otherwise() {
    let stranger = serving(include_bytes!("files/tls/stranger.pem"), include_bytes!("files/tls/stranger-key.pem"));
    let call = format!("(let ((socket (net:connect \"localhost\" {stranger}))) (net:tls socket))");
    let refused = net(&call);
    assert!(
        refused.contains(&format!(": cannot start TLS with localhost:{stranger}: invalid peer certificate")),
        "{refused}"
    );
    let renamed = serving(TRUSTED.0, TRUSTED.1);
    let by_address = net(&format!("(let ((socket (net:connect \"127.0.0.1\" {renamed}))) (net:tls socket))"));
    assert!(by_address.contains(": invalid peer certificate"), "{by_address}");
    let closed = format!(
        "(let ((socket (net:connect \"localhost\" {}))) (try (net:tls socket) (fn (e kind) kind)) (net:read socket 1))",
        serving(include_bytes!("files/tls/stranger.pem"), include_bytes!("files/tls/stranger-key.pem"))
    );
    assert!(net(&closed).contains(": closed: #[closed socket"), "{}", net(&closed));
}

#[test]
fn tls_takes_a_plain_socket_net_connect_made() {
    let accepted = format!("{PAIR} (net:tls served))");
    assert!(net(&accepted).contains(": not connected by net:connect: #[socket 127.0.0.1:"), "{}", net(&accepted));
    assert_eq!(kind(&format!("{PAIR} (net:tls served))")), ":value");
}

#[cfg(target_os = "linux")]
#[test]
fn a_connection_a_timeout_cuts_short_leaves_no_thread_behind() {
    use std::net::{TcpListener, TcpStream};

    const ALONE: &str = "ASHLY_TEST_ALONE";
    if std::env::var_os(ALONE).is_none() {
        let name = "tests::net::a_connection_a_timeout_cuts_short_leaves_no_thread_behind";
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        let ran = child.args(["--exact", name, "--test-threads", "1"]).env(ALONE, "1").output().unwrap();
        let shown = String::from_utf8_lossy(&ran.stdout);
        assert!(ran.status.success() && shown.contains("1 passed"), "{shown}");
        return;
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let mut queued = Vec::new();
    while let Ok(stream) = TcpStream::connect_timeout(&address, Duration::from_millis(200)) {
        queued.push(stream);
        assert!(queued.len() < 1_000, "the listener's queue fills");
    }
    let threads = || std::fs::read_dir("/proc/self/task").unwrap().count();
    let before = threads();
    let call = format!("(require (ashly http)) (http:request \"http://127.0.0.1:{}/\" :timeout 0.05)", address.port());
    for _ in 0..20 {
        let shown = load(&call);
        assert!(shown.ends_with(": timed out"), "{shown}");
    }
    thread::sleep(Duration::from_millis(100));
    assert!(threads() <= before + 1, "{} threads, {before} before", threads());
}
