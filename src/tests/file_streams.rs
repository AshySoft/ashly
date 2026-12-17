use std::fs;

use super::load;

const CHUNK: usize = 65_536;

fn made(test: &str, files: &[(&str, &[u8])]) -> String {
    let directory = format!("target/tests/file_streams/{test}");
    let _ = fs::remove_dir_all(&directory);
    fs::create_dir_all(&directory).unwrap();
    for (name, bytes) in files {
        fs::write(format!("{directory}/{name}"), bytes).unwrap();
    }
    directory
}

fn file(text: &str) -> String {
    load(&format!("(require (ashly file))\n{text}"))
}

#[test]
fn lines_gives_each_line_without_its_ending() {
    let directory = made(
        "lines",
        &[("mixed.txt", b"one\r\ntwo\n\nthree"), ("ended.txt", b"a\nb\n"), ("empty.txt", b""), ("cr.txt", b"a\rb\r")],
    );
    for (name, wanted) in [
        ("mixed.txt", "(\"one\" \"two\" \"\" \"three\")"),
        ("ended.txt", "(\"a\" \"b\")"),
        ("empty.txt", "()"),
        ("cr.txt", "(\"a\\u000db\\u000d\")"),
    ] {
        assert_eq!(file(&format!("(collect (file:lines \"{directory}/{name}\"))")), wanted, "{name}");
    }
}

#[test]
fn a_line_running_past_the_65536_bytes_read_at_a_time_comes_whole() {
    let bytes = [&[b'a'; 70_000][..], b"\n", &[b'b'; CHUNK], b"\nc"].concat();
    let directory = made("long_lines", &[("long.txt", &bytes)]);
    assert_eq!(file(&format!("(collect (map 'length (file:lines \"{directory}/long.txt\")))")), "(70_000 65_536 1)");
}

#[test]
fn chunks_gives_the_bytes_in_vectors_of_65536() {
    let bytes: Vec<u8> = (0..2 * CHUNK + 1000).map(|at| (at % 251) as u8).collect();
    let directory = made("chunks", &[("long.bin", &bytes), ("empty.bin", b""), ("whole.bin", &bytes[..CHUNK])]);
    let long = format!("{directory}/long.bin");
    assert_eq!(file(&format!("(collect (map 'length (file:chunks {long:?})))")), "(65_536 65_536 1_000)");
    assert_eq!(file(&format!("(collect (map 'vector-type (file:chunks {long:?})))")), "(:uint8 :uint8 :uint8)");
    let read = format!("(file:read (fill :uint8 {}) {long:?} 0)", bytes.len());
    assert_eq!(file(&format!("(= (collect (chain (file:chunks {long:?})) :as (vector :uint8)) {read})")), "true");
    assert_eq!(file(&format!("(collect (map 'length (file:chunks \"{directory}/whole.bin\")))")), "(65_536)");
    assert_eq!(file(&format!("(collect (file:chunks \"{directory}/empty.bin\"))")), "()");
}

#[test]
fn a_stream_opens_its_file_at_the_first_item_asked() {
    let directory = made("lazy", &[]);
    let missing = format!("{directory}/missing.txt");
    assert_eq!(file(&format!("(begin (file:lines {missing:?}) (file:chunks {missing:?}) 1)")), "1");
    for stream in ["lines", "chunks"] {
        let given = file(&format!("(next (file:{stream} {missing:?}))"));
        assert!(given.starts_with(&format!("2:1: cannot read {missing}: ")), "{given}");
        assert_eq!(file(&format!("(try (next (file:{stream} {missing:?})) (fn (e kind) kind))")), ":system");
        let given = file(&format!("(next (file:{stream} {directory:?}))"));
        assert!(given.starts_with(&format!("2:1: cannot read {directory}: ")), "{given}");
    }
}

#[test]
fn a_path_is_checked_at_the_call() {
    for stream in ["lines", "chunks"] {
        assert!(file(&format!("(file:{stream} 3)")).starts_with("2:1: not of type :string or (vector "));
    }
}

#[test]
fn a_stream_that_has_ended_gives_its_end_again() {
    let directory = made("ended", &[("a.txt", b"a\n")]);
    let text =
        format!("(let ((s (file:lines \"{directory}/a.txt\"))) (list (call s :done) (call s :done) (call s :done)))");
    assert_eq!(file(&text), "(\"a\" :done :done)");
}

#[test]
fn a_stream_reads_on_from_the_file_it_opened() {
    let directory = made("replaced", &[("a.txt", b"one\ntwo\nthree\n")]);
    let path = format!("{directory}/a.txt");
    let text = format!(
        "(let ((s (file:lines {path:?})) (first (next s))) (file:replace \"new\\n\" {path:?}) (list first (collect s) (collect (file:lines {path:?}))))"
    );
    assert_eq!(file(&text), "(\"one\" (\"two\" \"three\") (\"new\"))");
}

#[test]
fn streams_read_their_files_side_by_side() {
    let directory = made("side", &[("a.txt", b"a1\na2\n"), ("b.txt", b"b1\nb2\n")]);
    let text = format!("(collect (zip (file:lines \"{directory}/a.txt\") (file:lines \"{directory}/b.txt\")))");
    assert_eq!(file(&text), "((\"a1\" \"b1\") (\"a2\" \"b2\"))");
}

#[test]
fn a_line_that_is_not_utf8_is_a_value_error() {
    let directory = made("bytes", &[("bad.txt", b"ok\n\xff\xfe\nafter\n")]);
    let path = format!("{directory}/bad.txt");
    let text = format!("(let ((s (file:lines {path:?}))) (list (next s) (try (next s) (fn (e kind) kind)) (next s)))");
    assert_eq!(file(&text), "(\"ok\" :value \"after\")");
    assert_eq!(file(&format!("(collect (file:lines {path:?}))")), "2:1: not valid UTF-8: [255 254]");
}

#[test]
fn reader_is_a_type() {
    assert_eq!(load("(list (type? 1 :reader) (has? (type-groups :reader) :int))"), "(false false)");
}
