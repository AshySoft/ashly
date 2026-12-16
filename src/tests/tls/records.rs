use std::collections::{BTreeSet, HashMap};
use std::io::Write;
use std::net::{Shutdown, TcpStream};
use std::sync::{Arc, Mutex};

use rustls::{AlertDescription, Error, KeyLog, PeerMisbehaved, ServerConnection};

use super::certificates::{Dice, Key, first_seed};
use super::{Door, Served, decoded, refusal, serve, sized};

const ALERT: u8 = 21;
const HANDSHAKE: u8 = 22;
const DATA: u8 = 23;
const STRAYS: [&[u8]; 6] = [
    &[4, 0, 0, 14, 0, 0, 14, 16, 0, 0, 0, 0, 0, 0, 1, 97, 0, 0],
    &[8, 0, 0, 2, 0, 0],
    &[11, 0, 0, 4, 0, 0, 0, 0],
    &[13, 0, 0, 11, 0, 0, 8, 0, 13, 0, 4, 0, 2, 4, 3],
    &[24, 0, 0, 1, 0],
    &[24, 0, 0, 1, 1],
];

#[derive(Debug, Default)]
struct Secrets(Mutex<HashMap<String, Vec<u8>>>);

struct Between<'a> {
    connection: &'a mut ServerConnection,
    tcp: &'a mut TcpStream,
    secrets: Arc<Secrets>,
    door: Door,
    dice: Dice,
}

impl KeyLog for Secrets {
    fn log(&self, label: &str, _: &[u8], secret: &[u8]) {
        self.0.lock().unwrap().insert(label.to_owned(), secret.to_vec());
    }
}

fn split(mut data: &[u8], header: usize) -> Vec<Vec<u8>> {
    let mut pieces = Vec::new();
    while !data.is_empty() {
        let size = usize::from(u16::from_be_bytes([data[header - 2], data[header - 1]]));
        let (piece, after) = data.split_at(header + size);
        pieces.push(piece.to_vec());
        data = after;
    }
    pieces
}

impl Dice {
    fn spoiled(&mut self, kind: u8, data: Vec<u8>) -> (u8, Vec<u8>) {
        let mut pieces = if kind == HANDSHAKE { split(&data, 4) } else { vec![data] };
        let at = self.below(pieces.len());
        match self.below(10) {
            0 => return (*self.pick(&[0, 20, ALERT, HANDSHAKE, DATA, 24]), pieces.concat()),
            1 => drop(pieces.remove(at)),
            2 => pieces.insert(at, self.pick(&pieces).clone()),
            3 => pieces.insert(at, self.pick(&STRAYS).to_vec()),
            5.. if kind == HANDSHAKE => {
                let (head, body) = pieces[at].split_at(4);
                let (near, far) = body.split_at(body.len().min(*self.pick(&[16, usize::MAX])));
                let mut near = near.to_vec();
                for _ in 0..=self.below(3) {
                    if !near.is_empty() {
                        self.spoil(&mut near);
                    }
                }
                pieces[at] = [&[head[0], 0][..], &sized(&[&near, far].concat())].concat();
            }
            _ => self.spoil(&mut pieces[at]),
        }
        (kind, pieces.concat())
    }
}

impl Between<'_> {
    fn hear(&mut self) -> Option<Error> {
        assert_ne!(self.connection.read_tls(self.tcp).unwrap(), 0);
        self.connection.process_new_packets().err()
    }

    fn relay(&mut self, label: &str, spoils: bool) {
        let suite = u16::from(self.connection.negotiated_cipher_suite().unwrap().suite());
        let secret = decoded(&self.secrets.0.lock().unwrap()[label]);
        self.door.inside(&format!(
            "(let ((opening (keys-of (get (suites) {suite}) {secret})) (sealing opening))
               (fn opened (record)
                 (let (((kind data) (unprotected opening record)))
                   (set opening (counted opening))
                   (bytes data (octets kind))))
               (fn resealed (data)
                 (let ((record (protected sealing data)))
                   (set sealing (counted sealing))
                   record))
               (fn renew ()
                 (set opening (renewed opening) sealing (renewed sealing))))"
        ));
        let mut sent = Vec::new();
        while self.connection.wants_write() {
            self.connection.write_tls(&mut sent).unwrap();
        }
        let (sealed, mut relayed): (Vec<_>, Vec<_>) = split(&sent, 5).into_iter().partition(|record| record[0] == DATA);
        let spoiled = spoils.then(|| self.dice.below(sealed.len()));
        for (at, record) in sealed.iter().enumerate() {
            let mut data = self.door.octets(&format!("(opened {})", decoded(record)));
            let mut kind = data.pop().unwrap();
            let renews = kind == HANDSHAKE && data[0] == 24;
            if spoiled == Some(at) {
                (kind, data) = self.dice.spoiled(kind, data);
            }
            let mut left = &data[..];
            loop {
                let whole = kind == ALERT || self.dice.below(2) == 0;
                let (piece, after) = left.split_at(if whole { left.len() } else { self.dice.below(left.len() + 1) });
                let padded = [piece, &[kind, 0, 0][..=self.dice.below(3)]].concat();
                relayed.push(self.door.octets(&format!("(resealed {})", decoded(&padded))));
                left = after;
                if left.is_empty() {
                    break;
                }
            }
            if renews {
                self.door.inside("(renew)");
            }
        }
        self.tcp.write_all(&relayed.concat()).unwrap();
        if spoils {
            let _ = self.tcp.shutdown(Shutdown::Write);
        }
    }

    fn played(mut self) -> Option<Error> {
        while !self.connection.wants_write() {
            let spoiled_ticket = self.hear();
            if spoiled_ticket.is_some() {
                return spoiled_ticket;
            }
        }
        let early = self.dice.below(2) == 0;
        self.relay("SERVER_HANDSHAKE_TRAFFIC_SECRET", early);
        if !early {
            while self.connection.is_handshaking() {
                assert_eq!(self.hear(), None);
            }
            for _ in 0..2 {
                self.connection.writer().write_all(b"some data").unwrap();
                self.connection.refresh_traffic_keys().unwrap();
            }
            self.connection.writer().write_all(b"more data").unwrap();
            self.connection.send_close_notify();
            self.relay("SERVER_TRAFFIC_SECRET_0", true);
        }
        refusal(self.connection, self.tcp)
    }
}

#[test]
fn records_spoiled_behind_their_encryption_give_data_or_an_error_of_tls() {
    let served = Served::new(&Key::p256());
    let configs = [served.plain(), served.asking()];
    let mut door = Door::new(&served.roots);
    let mut seen = BTreeSet::new();
    for seed in (first_seed()..).take(300) {
        let mut dice = Dice(seed);
        let mut config = dice.pick(&configs).clone();
        let secrets = Arc::new(Secrets::default());
        config.key_log = Arc::clone(&secrets) as Arc<dyn KeyLog>;
        if dice.below(4) > 0 {
            door.inside("(remember \"localhost\" :tickets ())");
        }
        let (port, ended) = serve(config, move |connection, tcp| {
            Between { connection, tcp, secrets, door: Door::new(&[]), dice }.played()
        });
        let shown = door.net(&format!(
            "(let ((socket (net:connect \"localhost\" {port})))
               (defer (net:close socket))
               (try (begin (net:tls socket)
                           (until (empty? (net:read socket 65_536)) ())
                           :data)
                    (fn (e kind) (list kind (replace (get e :message) (string socket) \"it\")))))"
        ));
        let heard = ended.join().unwrap_or_else(|_| panic!("seed {seed}: {shown}"));
        let faultless = heard.as_ref().is_none_or(|error| match error {
            Error::AlertReceived(alert) => *alert != AlertDescription::InternalError,
            other => *other == Error::PeerMisbehaved(PeerMisbehaved::IncorrectBinder),
        });
        assert!(faultless, "seed {seed}: {shown} {heard:?}");
        let failures = ["read it".to_owned(), format!("start TLS with localhost:{port}")];
        let failures = failures.map(|what| format!("(:system \"cannot {what}: "));
        let reason = failures.iter().find_map(|failure| shown.strip_prefix(failure));
        assert!(shown == ":data" || reason.is_some(), "seed {seed}: {shown}");
        seen.extend(reason.map(str::to_owned));
    }
    assert!(seen.len() > 15, "{seen:?}");
}
