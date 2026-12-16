use super::load;

fn packed(text: &str) -> String {
    load(&format!(
        "(require (ashly gzip)) (require (ashly zlib)) (require (ashly deflate)) (require (ashly zstd))\n{text}"
    ))
}

fn kind(call: &str) -> String {
    packed(&format!("(try {call} (fn (e kind) kind))"))
}

const GZIP: &str = "(vector :uint8 31 139 8 8 1 0 0 0 2 255 115 111 110 103 46 116 120 116 0 75 205 73 83 200 206 204 75 7 0 27 166 218 45 8 0 0 0)";
const ZLIB: &str = "(vector :uint8 120 156 75 205 73 83 200 206 204 75 7 0 13 82 3 1)";
const DEFLATE: &str = "(vector :uint8 75 205 73 83 200 206 204 75 7 0)";
const ZSTD: &str = "(vector :uint8 40 181 47 253 32 8 65 0 0 101 108 102 32 107 105 110 103)";

#[test]
fn decompress_reads_what_other_programs_write() {
    for (module, data) in [("gzip", GZIP), ("zlib", ZLIB), ("deflate", DEFLATE), ("zstd", ZSTD)] {
        assert_eq!(packed(&format!("(decode ({module}:decompress {data}))")), "\"elf king\"", "{module}");
    }
    assert_eq!(packed(&format!("(type (gzip:decompress {GZIP}))")), "(vector :uint8)");
}

#[test]
fn what_compress_writes_decompress_gives_back() {
    for module in ["gzip", "zlib", "deflate"] {
        for level in 0..=9 {
            assert_eq!(
                packed(&format!(
                    "(let ((text (join (collect (take (repeat \"elf king \") 500)))))
                       (= (decode ({module}:decompress ({module}:compress text :level {level}))) text))"
                )),
                "true",
                "{module} {level}"
            );
        }
    }
    assert_eq!(packed("(decode (zstd:decompress (zstd:compress (list \"elf \" (encode \"king\")))))"), "\"elf king\"");
    assert_eq!(packed("(= (gzip:decompress (gzip:compress \"\")) (vector :uint8))"), "true");
    assert_eq!(packed("(= (zstd:decompress (zstd:compress \"\")) (vector :uint8))"), "true");
    assert_eq!(packed("(slice (gzip:compress \"x\") :from 0 :to 10)"), "[31 139 8 0 0 0 0 0 0 255]");
    assert_eq!(packed("(= (gzip:compress \"same\") (gzip:compress \"same\"))"), "true");
}

#[test]
fn members_and_frames_run_together_read_in_turn() {
    assert_eq!(
        packed(&format!("(decode (gzip:decompress (append {GZIP} (gzip:compress \"!\")...)))")),
        "\"elf king!\""
    );
    assert_eq!(
        packed(&format!(
            "(decode (zstd:decompress (append (vector :uint8 80 42 77 24 2 0 0 0 9 9) (append {ZSTD} (zstd:compress \"!\")...)...)))"
        )),
        "\"elf king!\""
    );
}

#[test]
fn stream_gives_pieces_of_at_most_65536_bytes_from_chunks() {
    assert_eq!(
        packed(
            "(let ((data (gzip:compress (fill :uint8 200_000 :with 7)))
                   (chunks (map (fn (at) (slice data :from at :to (min (length data) (+ at 100)))) (range 0 (length data) :by 100))))
               (let ((pieces (collect (gzip:stream chunks))))
                 (list (every? (fn (piece) (<= (length piece) 65_536)) pieces)
                       (= (reduce (fn (all piece) (append all piece...)) pieces (vector :uint8)) (fill :uint8 200_000 :with 7)))))"
        ),
        "(true true)"
    );
    assert_eq!(
        packed("(map 'length (collect (gzip:stream (gzip:compress (fill :uint8 200_000)))))"),
        "(65_536 65_536 65_536 3_392)"
    );
    assert_eq!(packed(&format!("(map 'decode (collect (zlib:stream {ZLIB})))")), "(\"elf king\")");
    assert_eq!(
        packed(&format!(
            "(join (map 'decode (collect (deflate:stream (list (slice {DEFLATE} :from 0 :to 3) (slice {DEFLATE} :from 3 :to 10))))))"
        )),
        "\"elf king\""
    );
}

#[test]
fn chunks_cut_anywhere_read_as_their_whole_through_every_member() {
    for module in ["gzip", "zstd"] {
        for cut in [1, 2, 7, 11, 64, 1000] {
            assert_eq!(
                packed(&format!(
                    "(let ((text (join (map 'string (range 0 400))))
                           (member ({module}:compress text))
                           (data (append member ({module}:compress \"\")... member...))
                           (cuts (map (fn (at) (slice data :from at :to (min (length data) (+ at {cut}))))
                                      (range 0 (- (length data) 1) :by {cut}))))
                       (= (decode (collect (chain ({module}:stream cuts)) :as (vector :uint8))) (string text text)))"
                )),
                "true",
                "{module} {cut}"
            );
        }
    }
}

#[test]
fn data_that_is_not_valid_is_refused() {
    for (call, module) in [
        ("(gzip:decompress (vector :uint8))", "gzip"),
        ("(gzip:decompress (vector :uint8 1 2 3))", "gzip"),
        (&format!("(gzip:decompress (slice {GZIP} :from 0 :to 30))") as &str, "gzip"),
        (&format!("(gzip:decompress (append {GZIP} 0))"), "gzip"),
        (&format!("(gzip:decompress (append {GZIP} (slice {GZIP} :from 0 :to 15)...))"), "gzip"),
        (&format!("(gzip:decompress (put {GZIP} 30 0))"), "gzip"),
        (&format!("(zlib:decompress (put {ZLIB} 13 0))"), "zlib"),
        (&format!("(zlib:decompress (append {ZLIB} 0))"), "zlib"),
        ("(deflate:decompress (vector :uint8 3 2 0))", "deflate"),
        (&format!("(deflate:decompress (slice {DEFLATE} :from 0 :to 5))"), "deflate"),
        ("(zstd:decompress (vector :uint8 40 181 47))", "zstd"),
        (&format!("(zstd:decompress (slice {ZSTD} :from 0 :to 12))"), "zstd"),
        (&format!("(zstd:decompress (append {ZSTD} 0))"), "zstd"),
        ("(zstd:decompress (slice (zstd:compress \"elf\") :from 0 :to 10))", "zstd"),
    ] {
        assert_eq!(packed(call), format!("2:1: not valid {module} data"), "{call}");
    }
    assert_eq!(kind("(gzip:decompress (vector :uint8 1))"), ":value");
    assert_eq!(packed("(collect (gzip:stream (list (vector :uint8 1))))"), "2:1: not valid gzip data");
}

#[test]
fn levels_and_data_are_checked() {
    assert_eq!(packed("(gzip:compress \"a\" :level 10)"), "2:1: not a compression level: 10");
    assert_eq!(packed("(zlib:compress \"a\" :level -1)"), "2:1: not a compression level: -1");
    assert_eq!(kind("(deflate:compress \"a\" :level 10)"), ":value");
    assert_eq!(kind("(deflate:compress \"a\" :level 1.5)"), ":type");
    assert_eq!(packed("(gzip:compress 5)"), "2:1: not of type :string or (vector :uint8): 5");
    assert_eq!(packed("(zstd:decompress (list (vector :uint8) 'a))"), "2:1: not of type :string or (vector :uint8): a");
    assert_eq!(kind("(zstd:compress (vector :int64 1))"), ":type");
}
