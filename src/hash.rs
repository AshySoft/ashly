use std::array;
use std::hash::{BuildHasher, BuildHasherDefault, Hasher, RandomState};
use std::sync::LazyLock;

static SECRETS: LazyLock<Secrets> = LazyLock::new(Secrets::drawn);

const PAIR: usize = 16;
const LANES: usize = 3;

struct Secrets {
    text: [u64; 2 * LANES],
    number: u64,
}

impl Secrets {
    fn drawn() -> Self {
        let random = RandomState::new();
        Self { text: array::from_fn(|at| random.hash_one(at)), number: random.hash_one(2 * LANES) }
    }
}

pub(crate) fn number(kind: u64, value: u64) -> u64 {
    mix(SECRETS.number ^ kind, value)
}

pub(crate) fn mix(seed: u64, value: u64) -> u64 {
    let mixed = (seed.rotate_left(29) ^ value).wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    mixed ^ (mixed >> 31)
}

#[derive(Default)]
pub(crate) struct Addresses(u64);

impl Hasher for Addresses {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        self.0 = mix(self.0, text(bytes));
    }

    fn write_usize(&mut self, value: usize) {
        self.0 = mix(self.0, value as u64);
    }
}

pub(crate) type ByAddress = BuildHasherDefault<Addresses>;

pub(crate) fn text(bytes: &[u8]) -> u64 {
    hashed(&SECRETS.text, bytes)
}

fn hashed(secrets: &[u64; 2 * LANES], bytes: &[u8]) -> u64 {
    let length = bytes.len();
    let mut state = secrets[0];
    let (first, last) = match length {
        0 => (0, 0),
        1..4 => (u64::from(bytes[0]) << 8 | u64::from(bytes[length / 2]), bytes[length - 1].into()),
        4..8 => (half(bytes), half(&bytes[length - 4..])),
        8..=PAIR => (word(bytes), word(&bytes[length - 8..])),
        _ => {
            state = long(secrets, bytes);
            (word(&bytes[length - PAIR..]), word(&bytes[length - 8..]))
        }
    };
    fold(secrets[0] ^ length as u64, fold(first ^ secrets[1], last ^ state))
}

fn long(secrets: &[u64; 2 * LANES], bytes: &[u8]) -> u64 {
    let mut lanes = [secrets[0], secrets[LANES + 1], secrets[LANES + 2]];
    let mut left = bytes;
    while left.len() > PAIR * LANES {
        let (turn, rest) = left.split_at(PAIR * LANES);
        for (index, (lane, pair)) in lanes.iter_mut().zip(turn.as_chunks::<PAIR>().0).enumerate() {
            *lane = fold(word(pair) ^ secrets[index + 1], word(&pair[8..]) ^ *lane);
        }
        left = rest;
    }
    let mut state = lanes[0] ^ lanes[1] ^ lanes[2];
    while left.len() > PAIR {
        state = fold(word(left) ^ secrets[1], word(&left[8..]) ^ state);
        left = &left[PAIR..];
    }
    state
}

#[expect(clippy::cast_possible_truncation)]
fn fold(left: u64, right: u64) -> u64 {
    let full = u128::from(left) * u128::from(right);
    left ^ full as u64 ^ right ^ (full >> 64) as u64
}

fn word(bytes: &[u8]) -> u64 {
    u64::from_le_bytes(*bytes.first_chunk().expect("a word is read where there are 8 bytes"))
}

fn half(bytes: &[u8]) -> u64 {
    u32::from_le_bytes(*bytes.first_chunk().expect("half a word is read where there are 4 bytes")).into()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::{LANES, SECRETS, Secrets, hashed, text};

    fn all_differ(keys: impl Iterator<Item = Vec<u8>>) {
        let keys: HashSet<Vec<u8>> = keys.collect();
        let hashes: HashSet<u64> = keys.iter().map(|key| text(key)).collect();
        assert_eq!(hashes.len(), keys.len());
        let parts: HashSet<u64> = hashes.iter().map(|hash| hash & 0xffff_ffff).collect();
        assert!(parts.len() + 8 > keys.len());
    }

    #[test]
    fn strings_of_one_letter_have_hashes_of_their_own() {
        all_differ((0..2000).map(|length| vec![b'a'; length]));
        all_differ((0..2000).map(|length| vec![0; length]));
    }

    #[test]
    fn strings_that_differ_in_any_one_byte_have_hashes_of_their_own() {
        for length in [1, 2, 3, 4, 7, 8, 9, 15, 16, 17, 31, 32, 33, 48, 49, 64, 96, 97, 144, 145, 300] {
            let changed = |place: usize| {
                (0..=255).map(move |byte| {
                    let mut key = vec![b'a'; length];
                    key[place] = byte;
                    key
                })
            };
            all_differ((0..length).flat_map(changed));
        }
    }

    #[test]
    fn strings_of_the_same_parts_in_another_order_have_hashes_of_their_own() {
        for part in [8, 16, 48] {
            let of = |digit: u32| vec![b'a' + u8::try_from(digit).unwrap(); part];
            all_differ((0..4_u32.pow(6)).map(|order| (0..6).flat_map(|at| of(order / 4_u32.pow(at) % 4)).collect()));
        }
    }

    #[test]
    fn no_constant_in_a_string_hides_the_rest() {
        for secret in SECRETS.text {
            for length in [16, 32, 100] {
                for place in (0..length - 7).step_by(8).filter(|place| (place ^ 8) + 8 <= length) {
                    let key = |number: u64| {
                        let mut key = vec![b'a'; length];
                        key[place..place + 8].copy_from_slice(&secret.to_le_bytes());
                        key[place ^ 8..(place ^ 8) + 8].copy_from_slice(&number.to_le_bytes());
                        key
                    };
                    all_differ((0..500).map(key));
                }
            }
        }
    }

    const KNOWN: [u64; 2 * LANES] = [
        0x2d35_8dcc_aa6c_78a5,
        0x8bb8_4b93_962e_acc9,
        0x4b33_a62e_d433_d4a3,
        0x4d5a_2da5_1de1_aa47,
        0x6a09_e667_f3bc_c908,
        0xbb67_ae85_84ca_a73b,
    ];

    fn hashes(secrets: &[u64; 2 * LANES], second: u64) -> usize {
        let key = |at: u64| [at, 1, at ^ KNOWN[1] ^ KNOWN[2], second, 2, 3, 4, 5].map(u64::to_le_bytes).concat();
        (0..500).map(|at| hashed(secrets, &key(at))).collect::<HashSet<_>>().len()
    }

    #[test]
    fn keys_written_to_share_one_hash_share_none_under_secrets_drawn_anew() {
        let second = 1 ^ KNOWN[0] ^ KNOWN[4];
        assert_eq!(hashes(&KNOWN, second), 1);
        assert_eq!(hashes(&Secrets::drawn().text, second), 500);
        assert_ne!(Secrets::drawn().number, Secrets::drawn().number);
    }

    #[test]
    fn keys_repeating_a_word_in_two_lanes_spread_since_each_lane_starts_from_a_secret_of_its_own() {
        let joining = [
            0xfb5f_ae0e_9bc8_7c39,
            0x4cf7_356e_1755_26f3,
            0xe579_49aa_349c_783f,
            0xfbc1_d16d_3066_590f,
            KNOWN[4],
            KNOWN[5],
        ];
        assert_eq!(hashes(&joining, 1), 500);
    }
}
