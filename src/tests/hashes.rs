use super::load;

fn hash(text: &str) -> String {
    load(&format!("(require (ashly hash)) (require (ashly hex))\n{text}"))
}

fn kind(call: &str) -> String {
    hash(&format!("(try {call} (fn (e kind) kind))"))
}

#[test]
fn digests_give_their_bytes() {
    for (name, digest) in [
        ("md5", "900150983cd24fb0d6963f7d28e17f72"),
        ("sha1", "a9993e364706816aba3e25717850c26c9cd0d89d"),
        ("sha224", "23097d223405d8228642a477bda255b32aadbce4bda0b3f7e36c9da7"),
        ("sha256", "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"),
        ("sha384", "cb00753f45a35e8bb5a03d699ac65007272c32ab0eded1631a8b605a43ff5bed8086072ba1e7cc2358baeca134c825a7"),
        (
            "sha512",
            "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f",
        ),
        ("sha512-224", "4634270f707b6a54daae7530460842e20e37ed265ceee9a43e8924aa"),
        ("sha512-256", "53048e2681941ef99b2e29b76b4c7dabe4c2d0c634fc6d46e0e2f13107e7af23"),
        ("sha3-224", "e642824c3f8cf24ad09234ee7d3c766fc9a3a5168d0c94ad73b46fdf"),
        ("sha3-256", "3a985da74fe225b2045c172d6bd390bd855f086e3e9d525b46bfe24511431532"),
        (
            "sha3-384",
            "ec01498288516fc926459f58e2c6ad8df9b473cb0fc08c2596da7cf0e49be4b298d88cea927ac7f539f1edf228376d25",
        ),
        (
            "sha3-512",
            "b751850b1a57168a5693cd924b6b096e08f621827444f70d884f5d0240d2712e10e116e9192af3c91a7ec57647e3934057340b4cf408d5a56592f8274eec53f0",
        ),
        ("blake2s", "508c5e8c327c14e2e1a72ba34eeb452f37458b209ed63a294d999b4c86675982"),
        (
            "blake2b",
            "ba80a53f981c4d0d6a2797b69f12f6e94c212f14685ac4b74b12bb6fdbffa2d17d87c5392aab792dc252d5de4533cc9518d38aa8dbf1925ab92386edd4009923",
        ),
        ("blake3", "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"),
        ("xxh128", "06b05ab6733a618578af5f94892f3950"),
    ] {
        assert_eq!(hash(&format!("(hex:encode (hash:{name} \"abc\"))")), format!("\"{digest}\""), "{name}");
    }
    assert_eq!(hash("(type (hash:sha256 \"\"))"), "(vector :uint8)");
    assert_eq!(hash("(hex:encode (hash:md5 \"\"))"), "\"d41d8cd98f00b204e9800998ecf8427e\"");
}

#[test]
fn checksums_give_integers_and_words() {
    assert_eq!(hash("(hash:crc32 \"123456789\")"), "3_421_780_262");
    assert_eq!(hash("(hash:crc32 \"abc\")"), "891_568_578");
    assert_eq!(hash("(hash:adler32 \"Wikipedia\")"), "300_286_872");
    assert_eq!(hash("(hash:xxh32 \"abc\")"), "852_579_327");
    assert_eq!(hash("(hash:xxh64 \"abc\")"), "4_952_883_123_889_572_249");
    assert_eq!(hash("(hash:xxh64 \"\")"), "-1_205_034_819_632_174_695");
    assert_eq!(hash("(uint64 (hash:xxh64 \"\"))"), "17_241_709_254_077_376_921");
    assert_eq!(hash("(hash:xxh3 \"abc\")"), "8_696_274_497_037_089_104");
}

#[test]
fn every_hash_takes_strings_bytes_and_series_of_them() {
    let names = "'(hash:md5 hash:sha256 hash:sha3-256 hash:blake2b hash:blake3 hash:crc32 hash:adler32 hash:xxh32 hash:xxh64 hash:xxh3 hash:xxh128)";
    assert_eq!(
        hash(&format!(
            "(every? (fn (name) (let ((whole (call name \"héllo world\")))
                                (and (= whole (call name (encode \"héllo world\")))
                                     (= whole (call name (list \"hé\" (encode \"llo\") \"\" \" world\")))
                                     (= whole (call name (vector :any \"héllo \" \"world\")))
                                     (= whole (call name (stream (list (encode \"héllo\") \" world\")))))))
                     {names})"
        )),
        "true"
    );
    assert_eq!(hash("(= (hash:sha1 ()) (hash:sha1 \"\"))"), "true");
}

#[test]
fn anything_but_text_and_bytes_is_refused() {
    assert_eq!(hash("(hash:sha256 5)"), "2:1: not of type :string or (vector :uint8): 5");
    assert_eq!(hash("(hash:sha256 (list \"a\" 1))"), "2:1: not of type :string or (vector :uint8): 1");
    assert_eq!(hash("(hash:crc32 (vector :uint16 1))"), "2:1: not of type :string or (vector :uint8): 1");
    assert_eq!(hash("(hash:xxh3 'a)"), "2:1: not of type :string or (vector :uint8): a");
    assert_eq!(kind("(hash:md5 1.5)"), ":type");
}
