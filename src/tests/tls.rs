use std::fmt::Write as _;
use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rustls::crypto::CryptoProvider;
use rustls::crypto::aws_lc_rs::{self, cipher_suite, kx_group};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::server::WebPkiClientVerifier;
use rustls::server::danger::ClientCertVerifier;
use rustls::sign::{CertifiedKey, Signer, SigningKey, SingleCertAndKey};
use rustls::version::{TLS12, TLS13};
use rustls::{
    AlertDescription, Error, HandshakeKind, RootCertStore, ServerConfig, ServerConnection, SignatureAlgorithm,
    SignatureScheme, SupportedProtocolVersion,
};

use super::grants::Scratch;
use super::net::raw;
use super::{alone, interpreter, passed, shown, unhex};
use crate::Interpreter;
use crate::error::{self, Position};
use crate::modules::TLS;

mod certificates;
mod records;

use certificates::{Certificate, Key, names};

struct Door(Interpreter);

struct Served {
    roots: Vec<Vec<u8>>,
    certified: CertifiedKey,
}

#[derive(Debug)]
struct Only(Arc<dyn SigningKey>, SignatureScheme);

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut written, byte| {
        write!(written, "{byte:02x}").expect("a string takes every write");
        written
    })
}

fn decoded(bytes: &[u8]) -> String {
    format!("(inner hex-decode \"{}\")", hex(bytes))
}

fn listed(certificates: &[impl AsRef<[u8]>]) -> String {
    let each = certificates.iter().map(|one| decoded(one.as_ref()));
    format!("(list {})", each.collect::<Vec<_>>().join(" "))
}

const KEYS: &str = "(keys-of (get (suites) 4865) (fill :uint8 32))";

impl Door {
    fn new(roots: &[Vec<u8>]) -> Self {
        let mut door = Self(interpreter());
        door.net(
            "(require (ashly net))
             (fn echoed (socket count)
               (let ((sent (fill :uint8 count :with 7)) (got (vector :uint8)))
                 (net:write socket sent)
                 (while (< (length got) count)
                   (set got (append got (net:read socket 65536)...)))
                 (= got sent)))",
        );
        if !roots.is_empty() {
            door.inside(&format!("(fn trusted () (rooted {}))", listed(roots)));
        }
        door
    }

    fn stepping(roots: &[Vec<u8>]) -> Self {
        let mut door = Self::new(roots);
        door.inside(&format!(
            "(fn tried (fields records)
               (let ((keys {KEYS})
                     (sending keys)
                     (session (with (begun \"localhost\")
                                    {{:read keys
                                     :write keys
                                     :resumption (fill :uint8 32)
                                     :updates 0
                                     :replied false
                                     :chain ()
                                     :owed \"\"
                                     :retried false}}
                                    fields)))
                 (try (begin
                        (for ((kind text) records)
                          (let ((data (inner hex-decode text)))
                            (set session (stepped session
                                                  (if (= kind :raw) data (protected sending (if (= kind 0) data (bytes data (octets kind))))))
                                 sending (if (= kind :raw)
                                              sending
                                              (= text \"1800000100\")
                                              (renewed sending)
                                              (counted sending)))))
                        (list (get session :stage) (get session :data)))
                      (fn (e _) (list (get e :data :alert) (get e :message))))))"
        ));
        door
    }

    fn ticketing() -> Self {
        let mut door = Self::new(&[]);
        door.inside(&format!(
            "(fn give (server identity lifetime)
               (ticketed {{:server server :resumption (fill :uint8 32) :read {KEYS}}}
                         ()
                         (parts (bytes (wide lifetime 4) (octets 0 0 0 9 1 1) (sized 2 identity) (octets 0 0)))))"
        ));
        door
    }

    fn inside(&mut self, text: &str) -> String {
        let at = Position::start(error::TLS);
        let source = self.0.load_once(TLS, None, at, 1).expect("the module is compiled in");
        self.0.begin();
        match self.0.load_source(source, text, false) {
            Ok(value) => value.to_string(),
            Err(error) => error.to_string(),
        }
    }

    fn octets(&mut self, text: &str) -> Vec<u8> {
        unhex(self.inside(&format!("(inner hex-encode {text})")).trim_matches('"'))
    }

    fn net(&mut self, text: &str) -> String {
        shown(self.0.load(text))
    }

    fn tls(&mut self, host: &str, port: u16, then: &str) -> String {
        self.net(&format!("(let ((socket (net:tls (net:connect \"{host}\" {port})))) {then})"))
    }
}

impl SigningKey for Only {
    fn choose_scheme(&self, offered: &[SignatureScheme]) -> Option<Box<dyn Signer>> {
        offered.contains(&self.1).then(|| self.0.choose_scheme(&[self.1])).flatten()
    }

    fn algorithm(&self) -> SignatureAlgorithm {
        self.0.algorithm()
    }
}

impl Served {
    fn new(key: &Key) -> Self {
        Self::with(key, vec![names(&[(0x82, b"localhost"), (0x87, &[127, 0, 0, 1])])])
    }

    fn with(key: &Key, extensions: Vec<Vec<u8>>) -> Self {
        let (authority, issuer) = (Key::p256(), Key::p256());
        let between = Certificate::authority("Root", "Issuer").signed(&issuer, &authority);
        let leaf = Certificate::issued("Issuer", "server", extensions).signed(key, &issuer);
        let written = PrivateKeyDer::Pkcs8(key.pkcs8().into());
        let signing = aws_lc_rs::sign::any_supported_type(&written).unwrap();
        let chain = [leaf, between].map(CertificateDer::from).to_vec();
        Self { roots: vec![Certificate::root("Root", &authority)], certified: CertifiedKey::new(chain, signing) }
    }

    fn config(
        &self,
        provider: CryptoProvider,
        version: &'static SupportedProtocolVersion,
        clients: Arc<dyn ClientCertVerifier>,
    ) -> ServerConfig {
        ServerConfig::builder_with_provider(Arc::new(provider))
            .with_protocol_versions(&[version])
            .unwrap()
            .with_client_cert_verifier(clients)
            .with_cert_resolver(Arc::new(SingleCertAndKey::from(self.certified.clone())))
    }

    fn plain(&self) -> ServerConfig {
        self.config(aws_lc_rs::default_provider(), &TLS13, WebPkiClientVerifier::no_client_auth())
    }

    fn asking(&self) -> ServerConfig {
        let mut store = RootCertStore::empty();
        store.add(CertificateDer::from(self.roots[0].clone())).unwrap();
        let provider = aws_lc_rs::default_provider();
        let asking = WebPkiClientVerifier::builder_with_provider(Arc::new(store), Arc::new(provider.clone()));
        self.config(provider, &TLS13, asking.allow_unauthenticated().build().unwrap())
    }
}

pub(super) fn serve<T: Send + 'static>(
    config: ServerConfig,
    play: impl FnOnce(&mut ServerConnection, &mut TcpStream) -> T + Send + 'static,
) -> (u16, JoinHandle<T>) {
    raw(move |tcp| play(&mut ServerConnection::new(Arc::new(config)).unwrap(), tcp))
}

fn refusal(connection: &mut ServerConnection, tcp: &mut TcpStream) -> Option<Error> {
    let error = loop {
        match connection.complete_io(tcp) {
            Ok((0, 0)) => return None,
            Ok(_) => {}
            Err(error) => break error,
        }
    };
    error.get_ref().and_then(|inner| inner.downcast_ref::<Error>()).cloned()
}

fn echoed(connection: &mut ServerConnection, tcp: &mut TcpStream, count: usize) -> Vec<u8> {
    let mut stream = rustls::Stream::new(connection, tcp);
    let mut data = vec![0; count];
    stream.read_exact(&mut data).unwrap();
    stream.write_all(&data).unwrap();
    stream.flush().unwrap();
    data
}

fn rest(tcp: &mut TcpStream) -> Vec<u8> {
    let mut rest = Vec::new();
    let _ = tcp.read_to_end(&mut rest);
    rest
}

#[test]
fn the_handshake_takes_each_cipher_suite_and_either_key_exchange_group_and_is_resumed_the_next_time() {
    let served = Served::new(&Key::p256());
    for suite in [
        cipher_suite::TLS13_AES_256_GCM_SHA384,
        cipher_suite::TLS13_AES_128_GCM_SHA256,
        cipher_suite::TLS13_CHACHA20_POLY1305_SHA256,
    ] {
        for group in [kx_group::X25519MLKEM768, kx_group::X25519] {
            let provider =
                CryptoProvider { cipher_suites: vec![suite], kx_groups: vec![group], ..aws_lc_rs::default_provider() };
            let config = served.config(provider, &TLS13, WebPkiClientVerifier::no_client_auth());
            let mut door = Door::new(&served.roots);
            for kind in [HandshakeKind::Full, HandshakeKind::Resumed] {
                let (port, ended) = serve(config.clone(), |connection, tcp| {
                    let data = echoed(connection, tcp, 70_000);
                    assert_eq!(data, vec![7; 70_000]);
                    (
                        connection.negotiated_cipher_suite().unwrap().suite(),
                        connection.negotiated_key_exchange_group().unwrap().name(),
                        connection.handshake_kind().unwrap(),
                        connection.server_name().map(ToOwned::to_owned),
                    )
                });
                assert_eq!(door.tls("localhost", port, "(echoed socket 70000)"), "true");
                assert_eq!(ended.join().unwrap(), (suite.suite(), group.name(), kind, Some("localhost".to_owned())));
            }
        }
    }
}

#[test]
fn the_group_a_server_chose_leads_the_next_hello_and_a_second_one_starts_a_session_or_resumes_one() {
    let served = Served::new(&Key::p256());
    let [classic, hybrid] = [kx_group::X25519, kx_group::X25519MLKEM768].map(|group| {
        let provider = CryptoProvider { kx_groups: vec![group], ..aws_lc_rs::default_provider() };
        served.config(provider, &TLS13, WebPkiClientVerifier::no_client_auth())
    });
    let mut knowing = hybrid.clone();
    knowing.session_storage = Arc::clone(&classic.session_storage);
    let mut door = Door::new(&served.roots);
    for (config, kind, shares) in [
        (classic.clone(), HandshakeKind::Full, "(29)"),
        (hybrid, HandshakeKind::FullWithHelloRetryRequest, "(4_588 29)"),
        (classic, HandshakeKind::Full, "(29)"),
        (knowing, HandshakeKind::Resumed, "(4_588 29)"),
    ] {
        let (port, ended) = serve(config, |connection, tcp| {
            echoed(connection, tcp, 4);
            connection.handshake_kind().unwrap()
        });
        assert_eq!(door.tls("localhost", port, "(echoed socket 4)"), "true");
        assert_eq!(ended.join().unwrap(), kind);
        assert_eq!(door.inside("(keys (get (begun \"localhost\") :shares))"), shares);
    }
}

#[test]
fn each_ticket_is_offered_once_the_newest_first_and_eight_live_ones_are_kept_for_a_server() {
    let text = "(for (n (range 1 10)) (give \"localhost\" (octets n) 60))
                (give \"localhost\" (octets 11) 0)
                (map (fn (_)
                       (let ((ticket (get (begun \"LocalHost\") :ticket)))
                         (if ticket (nth (get ticket :identity) 0) ticket)))
                     (range 1 9))";
    assert_eq!(Door::ticketing().inside(text), "(10 9 8 7 6 5 4 3 false)");
}

#[test]
fn a_ticket_too_long_to_leave_a_hello_room_is_not_kept() {
    let text = "(give \"localhost\" (fill :uint8 32_769) 60)
                (give \"localhost\" (fill :uint8 32_768) 60)
                (map (fn (_)
                       (let ((ticket (get (begun \"localhost\") :ticket)))
                         (if ticket (length (get ticket :identity)) ticket)))
                     (range 1 2))";
    assert_eq!(Door::ticketing().inside(text), "(32_768 false)");
}

#[test]
fn a_ticket_past_its_lifetime_or_seven_days_is_dropped() {
    const WEEK: u32 = 604_800;
    let mut door = Door::ticketing();
    for (lifetime, age, offered) in
        [(60, 30, true), (60, 60, false), (WEEK + 60, WEEK - 30, true), (WEEK + 60, WEEK, false)]
    {
        let text = format!(
            "(give \"localhost\" \"old\" 60)
             (give \"localhost\" \"new\" {lifetime})
             (let (((newest older...) (get (recalled \"localhost\") :tickets)))
               (remember \"localhost\"
                         :tickets
                         (cons (put newest :since (- (get newest :since) (* {age} 1_000_000))) older))
               (list (get (begun \"localhost\") :ticket :identity)
                     (length (get (recalled \"localhost\") :tickets))))"
        );
        let wanted = if offered { "([110 101 119] 1)" } else { "([111 108 100] 0)" };
        assert_eq!(door.inside(&text), wanted, "{lifetime} {age}");
        door.inside("(remember \"localhost\" :tickets ())");
    }
}

#[test]
fn the_first_of_thirty_two_servers_is_forgotten_for_another() {
    let text = "(for (n (range 1 32)) (give (string n) \"t\" 60))
                (give \"1\" \"t\" 60)
                (give \"33\" \"t\" 60)
                (map (fn (n) (length (get (recalled (string n)) :tickets))) '(1 2 32 33))";
    assert_eq!(Door::ticketing().inside(text), "(0 1 1 1)");
}

#[test]
fn a_ticket_is_offered_with_its_age_in_milliseconds_hidden_by_the_number_the_server_added() {
    let text = "(let ((ticket {:identity \"id\"
                              :suite (get (suites) 4866)
                              :add 4_294_967_295
                              :since (- (inner time) 100_000_000)})
                      (read (parts (claimed ticket)))
                      (identities (parts (sized-in read 2))))
                  (list (sized-in identities 2)
                        (<= 99_999 (int-in identities 4) 109_999)
                        (done? identities)
                        (length (sized-in (parts (sized-in read 2)) 1))
                        (done? read)))";
    assert_eq!(Door::ticketing().inside(text), "([105 100] true true 48 true)");
}

#[test]
fn a_second_hello_offers_the_ticket_only_under_a_cipher_suite_of_its_hash() {
    let text = "(map (fn (suite)
                       (give \"localhost\" \"id\" 60)
                       (let ((again (retried (begun \"localhost\") \"\" suite {44 (octets 0 1 5)})))
                         (get (or (get again :ticket) {:identity false}) :identity)))
                     '(4865 4866 4867))";
    assert_eq!(Door::ticketing().inside(text), "([105 100] false [105 100])");
}

#[test]
fn a_server_proves_its_key_with_each_signature_scheme_tls_1_3_has() {
    let rsa = Key::rsa();
    for (key, scheme) in [
        (&Key::p256(), SignatureScheme::ECDSA_NISTP256_SHA256),
        (&Key::p384(), SignatureScheme::ECDSA_NISTP384_SHA384),
        (&Key::p521(), SignatureScheme::ECDSA_NISTP521_SHA512),
        (&Key::ed25519(), SignatureScheme::ED25519),
        (&rsa, SignatureScheme::RSA_PSS_SHA256),
        (&rsa, SignatureScheme::RSA_PSS_SHA384),
        (&rsa, SignatureScheme::RSA_PSS_SHA512),
    ] {
        let mut served = Served::new(key);
        served.certified.key = Arc::new(Only(Arc::clone(&served.certified.key), scheme));
        let (port, ended) = serve(served.plain(), |connection, tcp| echoed(connection, tcp, 4));
        assert_eq!(Door::new(&served.roots).tls("localhost", port, "(echoed socket 4)"), "true", "{scheme:?}");
        ended.join().unwrap();
    }
}

#[test]
fn the_hello_carries_the_extensions_rustls_sends_for_tls_1_3() {
    let mut provider = aws_lc_rs::default_provider();
    provider.kx_groups = vec![kx_group::X25519MLKEM768, kx_group::X25519];
    provider.cipher_suites.retain(|suite| suite.version().version == rustls::ProtocolVersion::TLSv1_3);
    let builder = rustls::ClientConfig::builder_with_provider(Arc::new(provider));
    let builder = builder.with_protocol_versions(&[&TLS13]).unwrap();
    let config = Arc::new(builder.with_root_certificates(RootCertStore::empty()).with_no_client_auth());
    let offered = |host: &'static str| {
        let mut client = rustls::ClientConnection::new(Arc::clone(&config), host.try_into().unwrap()).unwrap();
        let mut sent = Vec::new();
        client.write_tls(&mut sent).unwrap();
        Hello::read(&sent)
    };
    let (port, ended) = raw(hello);
    let refused = Door::new(&[]).tls("localhost", port, "socket");
    assert!(refused.ends_with(": the server closed the connection"), "{refused}");
    let (sent, wanted) = (ended.join().unwrap(), offered("localhost"));
    assert_eq!(sent.start, wanted.start);
    assert_eq!(sent.suites, wanted.suites);
    let ml_dsa = |mut hello: Hello| {
        let schemes = hello.extensions.iter_mut().find(|(kind, _)| *kind == 13).unwrap();
        let kept: Vec<u8> = schemes.1[2..].chunks(2).filter(|scheme| scheme[0] != 9).flatten().copied().collect();
        schemes.1 = kept;
        hello.extensions.sort();
        hello.extensions
    };
    assert_eq!(ml_dsa(sent), ml_dsa(wanted));
    let spelled = Door::new(&[]).octets("(get (begun (host-name \"WWW.Example.com.\")) :owed)");
    let spelled = Hello::read(&spelled);
    assert_eq!(ml_dsa(spelled), ml_dsa(offered("WWW.Example.com.")));
    let orders = "(distinct (map (fn (_) (map 'first (get (begun \"localhost\") :offers))) (range 1 5)))";
    assert_eq!(Door::new(&[]).inside(&format!("(> (length {orders}) 1)")), "true");
}

fn hello(tcp: &mut TcpStream) -> Hello {
    let mut head = [0; 5];
    tcp.read_exact(&mut head).unwrap();
    let mut body = vec![0; usize::from(u16::from_be_bytes([head[3], head[4]]))];
    tcp.read_exact(&mut body).unwrap();
    Hello::read(&[&head[..], &body].concat())
}

struct Hello {
    start: Vec<u8>,
    session: Vec<u8>,
    suites: Vec<u8>,
    extensions: Vec<(u16, Vec<u8>)>,
}

impl Hello {
    fn read(record: &[u8]) -> Self {
        let wide = |at: usize| usize::from(u16::from_be_bytes([record[at], record[at + 1]]));
        assert_eq!([record[43], record[76 + 2 + wide(76)], record[76 + 3 + wide(76)]], [32, 1, 0]);
        let mut at = 76 + 4 + wide(76);
        let end = at + 2 + wide(at);
        assert_eq!(end, record.len());
        at += 2;
        let mut extensions = Vec::new();
        while at < end {
            let (kind, size) = (wide(at), wide(at + 2));
            let mut data = record[at + 4..at + 4 + size].to_vec();
            if kind == 51 {
                let mut share = 2;
                while share < data.len() {
                    let start = share + 4;
                    share = start + usize::from(u16::from_be_bytes([data[start - 2], data[start - 1]]));
                    data[start..share].fill(0);
                }
            }
            extensions.push((u16::try_from(kind).unwrap(), data));
            at += 4 + size;
        }
        let suites = record[78..78 + wide(76)].to_vec();
        Self { start: [&record[..3], &record[9..11]].concat(), session: record[44..76].to_vec(), suites, extensions }
    }
}

#[test]
fn the_client_derives_the_secrets_keys_and_records_of_the_handshakes_in_rfc_8448() {
    let curve = "(fn groups () '(29 23))
                 (fn fresh-shares (group) (table group '(\"\" \"\")))
                 (fn agreed (_ _ _) (inner hex-decode (get traces 5 :shared)))
                 (fn greeted (session _) (noted session (inner hex-decode (nth (get traces 5 :hellos) 1))))";
    let mut door = Door::new(&[]);
    assert_eq!(door.inside(include_str!("files/tls/rfc8448.ash")), "ashly/tls:replayed");
    for (section, first) in [(3, ""), (4, ""), (7, ""), (5, curve)] {
        door.inside(first);
        assert_eq!(door.inside(&format!("(replayed {section})")), "(false ())", "section {section}");
    }
}

#[test]
fn a_server_speaking_only_tls_1_2_is_refused() {
    let served = Served::new(&Key::p256());
    let config = served.config(aws_lc_rs::default_provider(), &TLS12, WebPkiClientVerifier::no_client_auth());
    let (port, ended) = serve(config, refusal);
    let refused = Door::new(&served.roots).tls("localhost", port, "socket");
    assert!(
        refused.ends_with(&format!(": cannot start TLS with localhost:{port}: the server does not speak TLS 1.3")),
        "{refused}"
    );
    assert!(ended.join().unwrap().is_some());
}

#[test]
fn a_server_hears_why_its_certificate_is_refused() {
    let key = Key::p256();
    let local: (u8, &[u8]) = (0x82, b"localhost");
    let mut expired = Served::new(&key);
    let authority = Key::p256();
    let mut old = Certificate::issued("Root", "server", vec![names(&[local])]);
    old.validity = certificates::past();
    expired.certified.cert = vec![CertificateDer::from(old.signed(&key, &authority))];
    expired.roots = vec![Certificate::root("Root", &authority)];
    let mut stranger = Served::new(&key);
    stranger.roots = Served::new(&key).roots;
    let mut unvouched = Served::new(&key);
    unvouched.roots = vec![Certificate::root("Other", &authority)];
    let renamed = Served::with(&key, vec![names(&[(0x82, b"other.test")])]);
    let client = Served::with(&key, vec![names(&[local]), certificates::for_clients()]);
    for (served, reason, alert) in [
        (expired, "has expired", AlertDescription::CertificateExpired),
        (stranger, "or one of its issuers has a bad signature", AlertDescription::DecryptError),
        (unvouched, "has no issuer the system trusts", AlertDescription::UnknownCA),
        (renamed, "is for another name", AlertDescription::BadCertificate),
        (client, "is not for servers", AlertDescription::UnsupportedCertificate),
    ] {
        let (port, ended) = serve(served.plain(), refusal);
        let text = format!(
            "(let ((socket (net:connect \"localhost\" {port})))
               (list (try (net:tls socket) (fn (e kind) (list kind (get e :message))))
                     (try (net:read socket 1) (fn (e _) (starts-with? (get e :message) \"closed: \")))))"
        );
        assert_eq!(
            Door::new(&served.roots).net(&text),
            format!("((:system \"cannot start TLS with localhost:{port}: the server's certificate {reason}\") true)")
        );
        assert_eq!(ended.join().unwrap(), Some(Error::AlertReceived(alert)), "{reason}");
    }
}

#[test]
fn net_close_sends_the_close_of_tls_first_and_a_collected_socket_sends_none() {
    let served = Served::new(&Key::p256());
    let after = |text: &str| {
        let (port, ended) = serve(served.plain(), |connection, tcp| {
            echoed(connection, tcp, 4);
            let mut rest = Vec::new();
            rustls::Stream::new(connection, tcp).read_to_end(&mut rest).map_err(|error| error.kind())
        });
        (Door::new(&served.roots).tls("localhost", port, text), ended.join().unwrap())
    };
    let closed = after("(list (echoed socket 4) (net:close socket) (net:close socket))");
    assert_eq!(closed, ("(true () ())".to_owned(), Ok(0)));
    assert_eq!(after("(echoed socket 4)"), ("true".to_owned(), Err(io::ErrorKind::UnexpectedEof)));
}

#[test]
fn a_change_of_keys_by_the_server_is_followed_and_answered() {
    let served = Served::new(&Key::p256());
    let (port, ended) = serve(served.plain(), |connection, tcp| {
        for _ in 0..3 {
            echoed(connection, tcp, 4);
            connection.refresh_traffic_keys().unwrap();
            connection.refresh_traffic_keys().unwrap();
        }
        echoed(connection, tcp, 4)
    });
    let text = format!("(list{})", " (echoed socket 4)".repeat(4));
    assert_eq!(Door::new(&served.roots).tls("localhost", port, &text), "(true true true true)");
    ended.join().unwrap();
}

#[test]
fn changes_of_keys_before_the_client_writes_are_answered_once() {
    let text = format!(
        "(let ((keys {KEYS})
               (session (with (begun \"localhost\")
                              {{:stage :open :read keys :write keys :owed \"\" :updates 0 :replied false}}))
               (one (updated session () (parts (octets 1))))
               (two (updated one () (parts (octets 1)))))
           (list (unprotected keys (get one :owed)) (= (get two :owed) (get one :owed)) (get two :updates)))"
    );
    assert_eq!(Door::new(&[]).inside(&text), "((22 [24 0 0 1 0]) true 2)");
}

#[test]
fn the_client_changes_its_keys_before_a_cipher_reaches_its_limit() {
    let (port, ended) = raw(rest);
    let mut door = Door::new(&[]);
    let text = format!(
        "(let ((socket (inner net-connect \"localhost\" {port}))
               (keys (put {KEYS} :sequence 16_777_214)))
           (inner net-secure socket)
           (inner net-sealed socket (with (begun \"localhost\") {{:stage :open :write keys :owed \"\" :replied true}}) \"\" 0)
           (inner net-secured socket)
           (for (piece '(\"one\" \"two\" \"three\"))
             (send socket piece (inner net-started)))
           (get (inner net-session socket) :replied))"
    );
    assert_eq!(door.inside(&text), "false");
    drop(door);
    let sent = ended.join().unwrap();
    let opened = Door::new(&[]).inside(&format!(
        "(let ((read (parts {}))
               (keys (put {KEYS} :sequence 16_777_214))
               (seen ()))
           (until (done? read)
             (let ((record (bytes (call read 3) (sized 2 (sized-in read 2))))
                   ((kind data) (unprotected keys record)))
               (set seen (cons (list kind data) seen)
                    keys (if (= kind 22) (renewed keys) (counted keys)))))
           (list (get keys :sequence) (reverse seen)...))",
        decoded(&sent)
    ));
    assert_eq!(opened, "(2 (23 [111 110 101]) (22 [24 0 0 1 1]) (23 [116 119 111]) (23 [116 104 114 101 101]))");
}

#[test]
fn a_server_asking_for_a_certificate_is_told_there_is_none() {
    let served = Served::new(&Key::p256());
    let (port, ended) = serve(served.asking(), |connection, tcp| {
        echoed(connection, tcp, 4);
        connection.peer_certificates().is_none()
    });
    assert_eq!(Door::new(&served.roots).tls("localhost", port, "(echoed socket 4)"), "true");
    assert!(ended.join().unwrap());
}

#[test]
fn an_address_is_checked_against_the_addresses_of_the_certificate_and_sent_to_no_server() {
    let served = Served::new(&Key::p256());
    let (port, ended) = serve(served.plain(), |connection, tcp| {
        echoed(connection, tcp, 4);
        connection.server_name().map(ToOwned::to_owned)
    });
    assert_eq!(Door::new(&served.roots).tls("127.0.0.1", port, "(echoed socket 4)"), "true");
    assert_eq!(ended.join().unwrap(), None);
}

#[test]
fn a_connection_the_server_drops_without_the_close_of_tls_is_an_error_that_stays() {
    let served = Served::new(&Key::p256());
    let (port, ended) = serve(served.plain(), |connection, tcp| drop(echoed(connection, tcp, 4)));
    let text = "(let ((reason (fn (e kind) (list kind (nth (split (get e :message) :separator \": \") 1)))))
                  (list (echoed socket 4)
                        (try (net:read socket 1) reason)
                        (try (net:read socket 1) reason)
                        (try (net:write socket \"x\") reason)
                        (net:close socket)))";
    let lost = "(:system \"the server closed the connection without ending TLS\")";
    let shown = Door::new(&served.roots).tls("localhost", port, text);
    assert_eq!(shown, format!("(true {lost} {lost} {lost} ())"));
    ended.join().unwrap();
}

#[test]
fn a_stop_while_a_handshake_waits_closes_the_socket() {
    let (port, ended) = raw(rest);
    let mut door = Door::new(&[]);
    let stop = door.0.stop_flag();
    let stopping = thread::spawn(move || {
        thread::sleep(Duration::from_millis(200));
        stop.store(true, Ordering::Relaxed);
    });
    let started = Instant::now();
    let stopped = door.net(&format!("(const socket (net:connect \"localhost\" {port})) (net:tls socket)"));
    assert!(stopped.ends_with(": stopped"), "{stopped}");
    assert!(ended.join().unwrap().len() > 1_000);
    assert!(started.elapsed() < Duration::from_secs(5));
    stopping.join().unwrap();
}

struct Answer {
    version: u16,
    retry: bool,
    echo: bool,
    suite: u16,
    compression: u8,
    extensions: Vec<(u16, Vec<u8>)>,
    trailing: Vec<u8>,
}

impl Answer {
    fn right() -> Self {
        let share = [&[0, 29, 0, 32][..], &[9; 32]].concat();
        Self {
            version: 0x0303,
            retry: false,
            echo: true,
            suite: 0x1301,
            compression: 0,
            extensions: vec![(43, vec![3, 4]), (51, share)],
            trailing: Vec::new(),
        }
    }

    fn retry(extensions: &[(u16, &[u8])]) -> Self {
        let extensions = extensions.iter().map(|&(kind, data)| (kind, data.to_vec()));
        Self { retry: true, extensions: [(43, vec![3, 4])].into_iter().chain(extensions).collect(), ..Self::right() }
    }

    fn message(&self, session: &[u8]) -> Vec<u8> {
        const RETRY: [u8; 32] = [
            0xCF, 0x21, 0xAD, 0x74, 0xE5, 0x9A, 0x61, 0x11, 0xBE, 0x1D, 0x8C, 0x02, 0x1E, 0x65, 0xB8, 0x91, 0xC2, 0xA2,
            0x11, 0x16, 0x7A, 0xBB, 0x8C, 0x5E, 0x07, 0x9E, 0x09, 0xE2, 0xC8, 0xA8, 0x33, 0x9C,
        ];
        let extensions: Vec<u8> =
            self.extensions.iter().flat_map(|(kind, data)| [&kind.to_be_bytes()[..], &sized(data)].concat()).collect();
        let body = [
            &self.version.to_be_bytes()[..],
            if self.retry { &RETRY } else { &[5; 32] },
            &[32],
            if self.echo { session } else { &[6; 32] },
            &self.suite.to_be_bytes(),
            &[self.compression],
            &sized(&extensions),
            &self.trailing,
        ]
        .concat();
        [&[2, 0][..], &sized(&body)].concat()
    }
}

fn sized(data: &[u8]) -> Vec<u8> {
    [&u16::try_from(data.len()).unwrap().to_be_bytes()[..], data].concat()
}

fn record(kind: u8, data: &[u8]) -> Vec<u8> {
    [&[kind, 3, 3][..], &sized(data)].concat()
}

fn answered(door: &mut Door, answer: impl FnOnce(&[u8]) -> Vec<u8> + Send + 'static) -> (String, Vec<u8>) {
    let (port, ended) = raw(move |tcp| {
        let sent = hello(tcp);
        tcp.write_all(&answer(&sent.session)).unwrap();
        rest(tcp)
    });
    let shown = door.tls("localhost", port, "socket");
    let reason = shown.split_once(&format!("cannot start TLS with localhost:{port}: ")).map(|(_, reason)| reason);
    (reason.unwrap_or(&shown).to_owned(), ended.join().unwrap())
}

fn refused(answer: impl FnOnce(&[u8]) -> Vec<u8> + Send + 'static) -> (String, Option<u8>) {
    refused_by(&mut Door::new(&[]), answer)
}

fn refused_by(door: &mut Door, answer: impl FnOnce(&[u8]) -> Vec<u8> + Send + 'static) -> (String, Option<u8>) {
    let (reason, rest) = answered(door, answer);
    let alert = if let &[.., 21, 3, 3, 0, 2, 2, alert] = rest.as_slice() { Some(alert) } else { None };
    (reason, alert)
}

#[test]
fn an_answer_to_the_hello_tls_1_3_does_not_allow_is_refused_with_its_alert() {
    let share = || Answer::right().extensions[1].clone();
    let kept = || Answer::right().extensions[0].clone();
    let with = |extensions| Answer { extensions, ..Answer::right() };
    let unasked = "an extension nobody asked for: 16";
    let unoffered = "the server chose what the client did not offer";
    let alike = "the server asked for a second hello no different from the first";
    let older = "the server does not speak TLS 1.3";
    let useless = "a key share that does not work";
    for (answer, reason, alert) in [
        (with(vec![share()]), older, 70),
        (with(vec![(43, vec![3, 3]), share()]), older, 70),
        (Answer { echo: false, ..Answer::right() }, unoffered, 47),
        (Answer { compression: 1, ..Answer::right() }, unoffered, 47),
        (Answer { suite: 0x1304, ..Answer::right() }, unoffered, 47),
        (with(vec![kept(), share(), (16, vec![])]), unasked, 110),
        (with(vec![kept(), share(), (41, vec![0, 0])]), "an extension nobody asked for: 41", 110),
        (with(vec![kept(), share(), share()]), "an extension sent twice", 47),
        (with(vec![kept()]), "the server sent no key share", 109),
        (with(vec![kept(), (51, vec![0, 23, 0, 1, 4])]), "the server chose a key share the client did not send", 47),
        (with(vec![kept(), (51, vec![0, 29, 0, 1, 4])]), useless, 47),
        (with(vec![kept(), (51, [&[0x11, 0xEC, 4, 0x60][..], &[0; 1_120]].concat())]), useless, 47),
        (with(vec![kept(), (51, vec![0, 29, 0, 9])]), "a handshake message cut short", 50),
        (Answer { trailing: vec![0], ..Answer::right() }, "a handshake message longer than its parts", 50),
        (Answer::retry(&[]), alike, 47),
        (Answer::retry(&[(51, &[0, 29])]), alike, 47),
        (Answer::retry(&[(51, &[0, 23])]), "the server asked for a key share the client does not offer", 47),
        (Answer::retry(&[(44, &[0, 0])]), "an empty cookie", 50),
        (Answer::retry(&[(16, &[])]), unasked, 110),
    ] {
        let shown = refused(move |session| record(22, &answer.message(session)));
        assert_eq!(shown, (reason.to_owned(), Some(alert)));
    }
}

#[test]
fn a_server_resuming_a_session_the_client_did_not_offer_is_refused() {
    let unoffered = "the server resumed a session the client did not offer";
    for (suite, chosen, reason, alert) in [
        (0x1301, vec![0, 1], unoffered, 47),
        (0x1302, vec![0, 0], unoffered, 47),
        (0x1301, vec![0], "a handshake message cut short", 50),
        (0x1301, vec![0, 0, 0], "a handshake message longer than its parts", 50),
    ] {
        let mut door = Door::ticketing();
        door.inside("(give \"localhost\" \"id\" 60)");
        let mut answer = Answer { suite, ..Answer::right() };
        answer.extensions.push((41, chosen));
        let shown = refused_by(&mut door, move |session| record(22, &answer.message(session)));
        assert_eq!(shown, (reason.to_owned(), Some(alert)));
    }
}

#[test]
fn records_before_the_keys_tls_does_not_allow_are_refused_with_their_alert() {
    let early = "a handshake message out of turn";
    let turns = "a change of ciphers out of turn";
    let plain = "the server does not speak TLS";
    let failure = "the server sent the alert handshake-failure";
    let unnamed = "the server sent the alert unrecognized-name";
    for (sent, reason, alert) in [
        (b"HTTP/1.1 400 Bad Request\r\n".to_vec(), plain, Some(50)),
        (vec![22, 2, 0, 0, 1], plain, Some(50)),
        (vec![22, 3, 3, 0x48, 0], "a record longer than TLS allows", Some(50)),
        (vec![22, 3, 3, 0, 0], "an empty record", Some(50)),
        (record(24, &[1]), "a record of no kind TLS has", Some(50)),
        (record(23, &[1]), "data before the handshake is done", Some(10)),
        (record(20, &[1]), turns, Some(10)),
        (record(22, &[8, 0, 0, 0]), early, Some(10)),
        (record(22, &[2, 1, 0, 0]), "a handshake message longer than 65,535 bytes", Some(50)),
        (
            [record(22, &[2, 0, 0, 9]), record(21, &[2, 40])].concat(),
            "a handshake message broken off by another record",
            Some(10),
        ),
        (record(21, &[2, 40]), failure, None),
        (record(21, &[2, 99]), "the server sent the alert 99", None),
        (record(21, &[2, 70]), "the server does not speak TLS 1.3", None),
        (record(21, &[2]), "an alert of the wrong length", Some(50)),
        (record(21, &[3, 40]), failure, Some(47)),
        (record(21, &[1, 112]).repeat(5), unnamed, Some(50)),
        ([record(21, &[1, 112]).repeat(4), record(21, &[2, 40])].concat(), failure, None),
    ] {
        assert_eq!(refused(move |_| sent), (reason.to_owned(), alert));
    }
    for (warning, reason, alert) in [(112, unnamed, Some(50)), (90, failure, None)] {
        let shown = refused(move |session| {
            let asked = record(22, &Answer::retry(&[(44, &[0, 1, 5])]).message(session));
            [asked, record(21, &[1, warning]), record(21, &[2, 40])].concat()
        });
        assert_eq!(shown, (reason.to_owned(), alert));
    }
    let joined = refused(|session| record(22, &[Answer::right().message(session), vec![8, 0, 0, 0]].concat()));
    assert_eq!(joined, ("a handshake message across a change of keys".to_owned(), Some(10)));
}

#[test]
fn a_record_arriving_with_the_plain_text_before_tls_is_read_by_the_handshake() {
    let (port, ended) = raw(|tcp| {
        tcp.write_all(&[&b"ready\n"[..], &record(21, &[2, 40])].concat()).unwrap();
        rest(tcp)
    });
    let text =
        format!("(let ((socket (net:connect \"localhost\" {port}))) (next (net:lines socket)) (net:tls socket))");
    let refused = Door::new(&[]).net(&text);
    assert!(refused.ends_with(": the server sent the alert handshake-failure"), "{refused}");
    ended.join().unwrap();
}

#[test]
fn a_change_of_ciphers_goes_before_the_clients_first_encrypted_record() {
    let (reason, rest) = answered(&mut Door::new(&[]), |session| {
        let answer = record(22, &Answer::right().message(session));
        [answer, record(23, &[0; 32])].concat()
    });
    assert_eq!(reason, "a record does not decrypt");
    assert_eq!(rest[..11], [20, 3, 3, 0, 1, 1, 23, 3, 3, 0, 19]);
    assert_eq!(rest.len(), 30);
}

#[test]
fn nothing_follows_the_servers_last_handshake_message_under_its_keys() {
    let mut door = Door::new(&[]);
    let mut finished = |after: &str| {
        door.inside(&format!(
            "(let ((keys {KEYS})
                   (session (with (begun \"localhost\")
                                  {{:stage :finished :read keys :write keys :secret (fill :uint8 32) :group 29}}))
                   (closed (closing (get keys :suite) (get keys :secret) (get session :transcript)))
                   (record (protected keys (bytes (message 20 closed) {after} (octets 22)))))
               (try (get (stepped session record) :stage)
                    (fn (e _) (list (get e :data :alert) (get e :message)))))"
        ))
    };
    assert_eq!(finished("\"\""), ":open");
    assert_eq!(finished("(octets 4 0 0 0)"), "(:unexpected-message \"a handshake message across a change of keys\")");
}

#[test]
fn a_second_hello_is_asked_for_once_and_keeps_its_cipher_suite() {
    const COOKIE: (u16, &[u8]) = (44, &[0, 2, 5, 6]);
    let twice = |asked: &'static [(u16, &[u8])], second: Answer| {
        let (port, ended) = raw(move |tcp| {
            let first = hello(tcp);
            let asked = record(22, &Answer::retry(asked).message(&first.session));
            tcp.write_all(&[asked, record(20, &[1])].concat()).unwrap();
            let mut changed = [0; 6];
            tcp.read_exact(&mut changed).unwrap();
            let again = hello(tcp);
            tcp.write_all(&record(22, &second.message(&again.session))).unwrap();
            rest(tcp);
            (changed, first, again)
        });
        let shown = Door::new(&[]).tls("localhost", port, "socket");
        let (changed, mut first, mut again) = ended.join().unwrap();
        assert_eq!(changed, [20, 3, 3, 0, 1, 1]);
        assert_eq!(again.extensions.remove(0), (COOKIE.0, COOKIE.1.to_vec()));
        let shares = first.extensions.iter().position(|(kind, _)| *kind == 51).unwrap();
        let shares = [first.extensions.remove(shares).1, again.extensions.remove(shares).1];
        assert_eq!((first.session, first.extensions), (again.session, again.extensions));
        (shown.rsplit_once(": ").unwrap().1.to_owned(), shares)
    };
    let (reason, [first, again]) = twice(&[COOKIE], Answer::retry(&[(44, &[0, 1, 5])]));
    assert_eq!(reason, "the server asked for a second hello twice");
    assert_eq!(first, again);
    let (reason, [_, again]) = twice(&[COOKIE, (51, &[0, 29])], Answer { suite: 0x1302, ..Answer::right() });
    assert_eq!(reason, "the server changed its cipher suite");
    assert_eq!(again, [&[0, 36, 0, 29, 0, 32][..], &[0; 32]].concat());
}

#[test]
fn a_second_hello_follows_the_digest_of_the_first_in_the_transcript() {
    let text = "(let ((session (begun \"localhost\"))
                      (asked (octets 2 0 0 0))
                      (again (retried session asked 4866 {44 (octets 0 1 5)}))
                      (hello (slice (get again :owed) :from 11)))
                  (= (get again :transcript)
                     (bytes (octets 254 0 0 48) (inner tls-digest :sha384 (get session :transcript)) asked hello)))";
    assert_eq!(Door::new(&[]).inside(text), "true");
}

#[test]
fn a_hello_longer_than_a_record_goes_in_several() {
    let text = "(let ((asked (octets 2 0 0 0))
                      (again (retried (begun \"localhost\") asked 4866 {44 (sized 2 (fill :uint8 20_000))}))
                      (read (parts (slice (get again :owed) :from 6)))
                      (pieces ()))
                  (until (done? read)
                    (set pieces (append pieces (list (call read 3) (sized-in read 2)))))
                  (list (map 'first pieces)
                        (length (nth (first pieces) 1))
                        (= (get again :transcript)
                           (bytes (slice (get again :transcript) :to 52) asked (map (fn ((_ piece)) piece) pieces)...))))";
    assert_eq!(Door::new(&[]).inside(text), "(([22 3 3] [22 3 3]) 16_384 true)");
}

#[test]
fn the_pieces_of_a_handshake_message_are_joined_for_its_length_and_again_once_it_is_whole() {
    let text = "(let ((session (begun \"localhost\")) (held ()))
                  (for (piece (list (octets 2) (octets 0 0) (octets 9) (octets 1) (octets 2 3)))
                    (set session (stepped session (framed 22 3 piece))
                         held (append held (map 'length (get session :pending)))))
                  held)";
    assert_eq!(Door::new(&[]).inside(text), "((1) (2 1) (4) (1 4) (2 1 4))");
}

#[test]
fn encrypted_records_tls_does_not_allow_are_refused_with_their_alert() {
    let mut door = Door::stepping(&[]);
    let empty = "(23 \"\") ".repeat(33);
    let updates = "(22 \"1800000100\") ".repeat(33);
    let apart = format!("{0} (23 \"61\") {0}", "(22 \"1800000100\") ".repeat(20));
    let full = "61".repeat(16_384);
    let decrypts = "(:bad-record-mac \"a record does not decrypt\")";
    let kinds = "(:unexpected-message \"an encrypted record of no kind TLS has\")";
    let turn = "(:unexpected-message \"a handshake message out of turn\")";
    let ciphers = "(:unexpected-message \"a change of ciphers out of turn\")";
    let failure = "(() \"the server sent the alert handshake-failure\")";
    let broken = "(:unexpected-message \"a handshake message broken off by another record\")";
    for (stage, records, wanted) in [
        (":open", "(23 \"6869\")".to_owned(), "(:open [104 105])"),
        (":open", "(0 \"6869170000\")".to_owned(), "(:open [104 105])"),
        (":open", "(22 \"0400000f00000e100000000001610001620000\")".to_owned(), "(:open \"\")"),
        (":open", "(22 \"0400000e00000e1000000000016100000000\")".to_owned(), "(:decode-error \"an empty ticket\")"),
        (
            ":open",
            "(22 \"0400001700000e1000000000016100016200080001000000010000\")".to_owned(),
            "(:illegal-parameter \"an extension sent twice\")",
        ),
        (
            ":open",
            "(22 \"0400001000000e10000000000161000162000000\")".to_owned(),
            "(:decode-error \"a handshake message longer than its parts\")",
        ),
        (":open", "(22 \"18\") (22 \"00000100\")".to_owned(), "(:open \"\")"),
        (":open", "(22 \"\") (22 \"18\") (22 \"\") (22 \"00000100\")".to_owned(), "(:open \"\")"),
        (":open", "(22 \"\") (23 \"61\")".to_owned(), "(:open [97])"),
        (
            ":open",
            "(22 \"04\") (22 \"0000\") (22 \"0f\") (22 \"00000e100000\") (22 \"0000016100016200000400\") (22 \"000f00000e100000000001610001620000\") (23 \"61\")".to_owned(),
            "(:open [97])",
        ),
        (":open", "(21 \"0100\")".to_owned(), "(:open false)"),
        (":open", "(21 \"015a\")".to_owned(), "(:open \"\")"),
        (":open", "(21 \"0228\")".to_owned(), failure),
        (":open", format!("(0 \"{full}17\")"), ""),
        (":open", format!("(0 \"{full}1700\")"), "(:record-overflow \"a record holds more than TLS allows\")"),
        (":open", "(:raw \"170303000548656c6c6f\")".to_owned(), decrypts),
        (":open", format!("(:raw \"1703030020{}\")", "00".repeat(32)), decrypts),
        (":open", "(0 \"0000\")".to_owned(), kinds),
        (":open", "(20 \"01\")".to_owned(), kinds),
        (":open", "(24 \"01\")".to_owned(), "(:decode-error \"a record of no kind TLS has\")"),
        (":open", "(:raw \"140303000101\")".to_owned(), ciphers),
        (":open", empty, "(:unexpected-message \"too many empty records\")"),
        (":open", apart, "(:open [97])"),
        (":open", updates, "(:unexpected-message \"too many changes of keys\")"),
        (":open", "(22 \"1800000102\")".to_owned(), "(:illegal-parameter \"a change of keys of no kind TLS has\")"),
        (
            ":open",
            "(22 \"180000010018\")".to_owned(),
            "(:unexpected-message \"a handshake message across a change of keys\")",
        ),
        (":open", "(22 \"18\") (23 \"61\")".to_owned(), broken),
        (":open", "(22 \"08000000\")".to_owned(), turn),
        (":extensions", "(:raw \"140303000101\") (:raw \"15030300020228\")".to_owned(), failure),
        (":extensions", "(:raw \"140303000102\")".to_owned(), ciphers),
        (":extensions", "(:raw \"140303000101\") (:raw \"140303000101\") (:raw \"140303000101\")".to_owned(), ciphers),
        (":extensions", "(22 \"080000020000\")".to_owned(), "(:certificate \"\")"),
        (":extensions", "(22 \"0800000a0008000a000400020017\")".to_owned(), "(:certificate \"\")"),
        (
            ":extensions",
            "(22 \"08000006000400100000\")".to_owned(),
            "(:unsupported-extension \"an extension nobody asked for: 16\")",
        ),
        (
            ":extensions",
            "(22 \"08000006000400330000\")".to_owned(),
            "(:unsupported-extension \"an extension nobody asked for: 51\")",
        ),
        (
            ":extensions",
            "(22 \"0800000700050000000100\")".to_owned(),
            "(:decode-error \"an extension longer than its parts\")",
        ),
        (":extensions", "(22 \"0b000000\")".to_owned(), turn),
        (":certificate", "(22 \"0d00000b000008000d000400020403\")".to_owned(), "(:requested \"\")"),
        (
            ":certificate",
            "(22 \"0d000003000000\")".to_owned(),
            "(:missing-extension \"a request for a certificate naming no signature schemes\")",
        ),
        (
            ":certificate",
            "(22 \"0d00000401050000\")".to_owned(),
            "(:decode-error \"a request for a certificate with a context\")",
        ),
        (":requested", "(22 \"0d000003000000\")".to_owned(), turn),
        (":certificate", "(22 \"0b00000a00000006000001610000\")".to_owned(), "(:verify \"\")"),
        (
            ":certificate",
            "(22 \"0d00000b000008000d0004000204030b0000\") (22 \"0a00000006000001610000\")".to_owned(),
            "(:verify \"\")",
        ),
        (":certificate", "(22 \"0b00000400000000\")".to_owned(), "(:decode-error \"the server sent no certificate\")"),
        (
            ":certificate",
            "(22 \"0b0000050105000000\")".to_owned(),
            "(:decode-error \"the server's certificates carry a context\")",
        ),
        (
            ":certificate",
            "(22 \"0b00000e0000000a00000161000400120000\")".to_owned(),
            "(:unsupported-extension \"an extension nobody asked for: 18\")",
        ),
        (
            ":finished",
            "(22 \"1400000100\")".to_owned(),
            "(:decrypt-error \"the server's handshake does not match the client's\")",
        ),
    ] {
        let shown = door.inside(&format!("(tried {{:stage {stage}}} '({records}))"));
        if wanted.is_empty() {
            assert!(shown.starts_with("(:open [97 97 "), "{records}");
        } else {
            assert_eq!(shown, wanted, "{stage} {records}");
        }
    }
}

#[test]
fn a_server_proving_its_certificate_with_a_wrong_signature_or_scheme_is_refused() {
    let served = Served::new(&Key::p256());
    let chain = listed(&served.certified.cert);
    let mut door = Door::stepping(&served.roots);
    let unproved = "(:decrypt-error \"the server did not prove its certificate is its own\")";
    let unoffered = "(:illegal-parameter \"the server signed with a scheme the client did not offer\")";
    for (scheme, refused) in [("0403", unproved), ("0807", unproved), ("0401", unoffered), ("0904", unoffered)] {
        let proof = format!("(tried {{:stage :verify :chain {chain}}} '((22 \"0f000005{scheme}000100\")))");
        assert_eq!(door.inside(&proof), refused, "{scheme}");
    }
}

#[test]
fn a_host_tls_cannot_check_is_refused_before_anything_is_sent() {
    if ("127.1", 0).to_socket_addrs().is_err() {
        return;
    }
    let (port, ended) = raw(rest);
    let refused = Door::new(&[]).tls("127.1", port, "socket");
    assert!(refused.ends_with(&format!(": cannot start TLS with 127.1:{port}: not a host name")), "{refused}");
    assert_eq!(ended.join().unwrap(), b"");
}

#[test]
fn the_trusted_certificates_are_those_of_the_file_and_directories_the_environment_names() {
    const SUBJECTS: [&str; 3] = ["File", "Both", "Directory"];
    let name = "tests::tls::the_trusted_certificates_are_those_of_the_file_and_directories_the_environment_names";
    if alone(name).is_none() {
        let mut door = Door::new(&[]);
        let counted = SUBJECTS.map(|subject| {
            let subject = decoded(&certificates::name_of(subject));
            door.inside(&format!("(length (get (trusted) (text-key {subject})))"))
        });
        assert_eq!(counted, ["1", "1", "1"]);
        assert_eq!(door.inside("(length (trusted))"), "4");
        return;
    }
    let key = Key::ed25519();
    let [file, both, directory] = SUBJECTS.map(|subject| {
        let encoded = decoded(&Certificate::root(subject, &key));
        let encoded = Door::new(&[]).inside(&format!("(text-key {encoded})"));
        let body: Vec<&str> =
            encoded.trim_matches('"').as_bytes().chunks(64).map(|line| str::from_utf8(line).unwrap()).collect();
        format!("subject={subject}\n-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n", body.join("\n"))
    });
    let held = Scratch::new("trusted");
    let written = |name: &str, text: &str| std::fs::write(held.at(name), text).unwrap();
    for directory in ["one", "two", "two/deeper"] {
        std::fs::create_dir(held.at(directory)).unwrap();
    }
    let file_text = format!("{file}-----BEGIN CERTIFICATE-----\n?\n-----END CERTIFICATE-----\n{both}");
    written("file.pem", &file_text);
    written("one/both.pem", &both);
    written("one/directory.pem", &directory);
    written("two/again.pem", &directory.replace('\n', "  \n"));
    written("two/other.txt", "no certificate");
    written("two/deeper/unread.pem", &file);
    let directories = std::env::join_paths([held.at("one"), held.at("two")]).unwrap();
    let files = [Some(held.at("file.pem")), cfg!(unix).then(|| "/dev/stdin".into())];
    if cfg!(unix) {
        let made = std::process::Command::new("mkfifo").arg(held.at("two/waits.pem")).status();
        assert!(made.unwrap().success());
    }
    let started = Instant::now();
    for path in files.into_iter().flatten() {
        let mut child = alone(name)
            .unwrap()
            .env("SSL_CERT_FILE", path)
            .env("SSL_CERT_DIR", &directories)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let _ = child.stdin.take().unwrap().write_all(file_text.as_bytes());
        while child.try_wait().unwrap().is_none() {
            if started.elapsed() > Duration::from_secs(20) {
                child.kill().unwrap();
            }
            thread::sleep(Duration::from_millis(5));
        }
        passed(&child.wait_with_output().unwrap());
    }
}

#[test]
fn the_certificates_of_a_pem_text_are_those_rustls_finds_in_it() {
    const PLAIN: [&str; 4] = [
        "-----BEGIN CERTIFICATE-----\nQUJD\n-----END CERTIFICATE-----",
        "-----BEGIN CERTIFICATE-----",
        "QUJD",
        "-----END CERTIFICATE-----",
    ];
    const ODD: [&str; 24] = [
        "-----BEGIN CERTIFICATE-----\nQR==\n-----END CERTIFICATE-----",
        "-----BEGIN CERTIFICATE-----\nQUJ\n-----END CERTIFICATE-----",
        "-----BEGIN CERTIFICATE-----  ",
        "-----BEGIN CERTIFICATE- - ---",
        "-----BEGIN CERTIFICATE-----\t",
        "-----BEGIN CERTIFICATE------",
        "-----BEGIN CERTIFICATE -----",
        "-----BEGIN TRUSTED CERTIFICATE-----",
        "-----BEGIN -----",
        "x-----BEGIN CERTIFICATE-----",
        " -----BEGIN CERTIFICATE-----",
        "-----END CERTIFICATE-----x",
        "-----END CERTIFICATE ----- ",
        "-----END TRUSTED CERTIFICATE-----",
        "-----END -----",
        "x-----END CERTIFICATE-----",
        "Q UJ\tD ",
        "\u{b}QUJD\u{c}",
        "QUI=",
        "QUI",
        "QQ= =",
        "QQ",
        "?",
        "",
    ];
    let mut door = Door::new(&[]);
    let mut dice = certificates::Dice(2);
    let mut found = 0;
    for _ in 0..3_000 {
        let mut text = String::new();
        for _ in 0..=dice.below(9) {
            text += if dice.below(2) == 0 { dice.pick(&PLAIN) } else { dice.pick(&ODD) };
            text += dice.pick(&["\n", "\n", "\r\n", "\r"]);
        }
        let wanted: Vec<String> =
            CertificateDer::pem_slice_iter(text.as_bytes()).flatten().map(|one| hex(&one)).collect();
        let given = door.inside(&format!(
            "(map (fn (one) (inner hex-encode (inner base64-decode one false true)))
                  (filter (fn (one) (try (begin (inner base64-decode one false true) true) (fn (_ _) false)))
                          (encoded-in (inner bytes-text (list {})))))",
            decoded(text.as_bytes())
        ));
        let shown: Vec<&str> = given.split('"').skip(1).step_by(2).collect();
        assert_eq!(shown, wanted, "{text:?} gives {given}");
        found += wanted.len();
    }
    assert!(found > 1_000, "{found}");
}

#[test]
fn a_program_that_starts_no_tls_compiles_none_of_it() {
    let mut interpreter = interpreter();
    let held = |interpreter: &Interpreter| interpreter.unread.keys().filter(|name| name.module() == TLS).count();
    assert_eq!(held(&interpreter), 0);
    shown(interpreter.load("(require (ashly net)) (require (ashly http)) (require (ashly websocket))"));
    let forms = crate::modules::core_text(TLS).unwrap().lines().filter(|line| line.starts_with("(fn ")).count();
    assert_eq!(held(&interpreter), forms);
    assert_eq!(shown(interpreter.load("(require (ashly tls))")), "1:1: no module ashly/tls");
    interpreter.ready_all();
    assert_eq!(held(&interpreter), 0);
}
