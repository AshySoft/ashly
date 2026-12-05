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
                         (served (net:accept server)))";

#[test]
fn a_socket_writes_bytes_another_reads_and_reads_end_once_it_closes() {
    let text = format!(
        "{PAIR} (net:write client \"ping\") (net:write client [:uint8 33]) (net:close client) (list (net:read served 10) (net:read served 10) (net:read served 10)))"
    );
    assert_eq!(net(&text), "([:uint8 112 105 110 103 33] [:uint8] [:uint8])");
    let bounded = format!("{PAIR} (net:write client \"abcdef\") (list (net:read served 4) (net:read served 4)))");
    assert_eq!(net(&bounded), "([:uint8 97 98 99 100] [:uint8 101 102])");
    assert_eq!(net(&format!("{PAIR} (net:write client \"hi\"))")), "\"hi\"");
}

#[test]
fn lines_read_a_line_at_a_time_and_leave_the_rest_for_reads() {
    let text = format!(
        "{PAIR} (net:write client (string \"one\" (character 13) \"\\ntwo\\nrest\")) (net:close client) (let ((lines (net:lines served))) (list (next lines) (next lines) (net:read served 2) (collect lines))))"
    );
    assert_eq!(net(&text), "(\"one\" \"two\" [:uint8 114 101] (\"st\"))");
    let bad = format!("{PAIR} (net:write client [:uint8 255 10]) (next (net:lines served)))");
    assert!(net(&bad).ends_with("not valid UTF-8: [:uint8 255]"), "{}", net(&bad));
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
        ("(net:close 3)", "not of type :socket, :listener or :udp: 3", ":type"),
    ] {
        assert!(net(call).contains(wanted), "{call} {}", net(call));
        assert_eq!(kind(call), kind_wanted, "{call}");
    }
    let counted = format!("{PAIR} (net:read served 0))");
    assert!(net(&counted).ends_with("count below 1: 0"), "{}", net(&counted));
}

#[test]
fn a_failure_the_system_reports_names_what_failed() {
    let refused = "(let ((listener (net:listen \"127.0.0.1\" 0)) (port (get (net:local listener) :port))) (net:close listener) (net:connect \"127.0.0.1\" port))";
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
                  (net:send a [:uint8 1 2 3] \"127.0.0.1\" port)
                  (let ((first (net:receive b 2)) (second (net:receive b 10)))
                    (list (get first :data) (= (get first :port) (get (net:local a) :port)) (get first :host) (get second :data))))";
    assert_eq!(net(text), "([:uint8 112 105] true \"127.0.0.1\" [:uint8 1 2 3])");
}

#[test]
fn lookup_gives_a_hosts_addresses_once_each() {
    assert_eq!(net("(net:lookup \"127.0.0.1\")"), "(\"127.0.0.1\")");
    assert_eq!(net("(net:lookup \"::1\")"), "(\"::1\")");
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

#[test]
fn a_handle_no_later_code_reads_is_closed_and_a_defer_keeps_one_open() {
    let unread =
        "(let ((server (net:listen \"127.0.0.1\" 0))) (net:connect \"127.0.0.1\" (get (net:local server) :port)))";
    assert!(net(unread).contains(": cannot connect to 127.0.0.1:"), "{}", net(unread));
    let deferred = "(let ((server (net:listen \"127.0.0.1\" 0))) (defer (net:close server)) (type (net:connect \"127.0.0.1\" (get (net:local server) :port))))";
    assert_eq!(net(deferred), ":socket");
}
