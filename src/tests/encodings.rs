use super::load;

fn encodings(text: &str) -> String {
    load(&format!("(require (ashly base64)) (require (ashly hex))\n{text}"))
}

fn kind(call: &str) -> String {
    encodings(&format!("(try {call} (fn (e kind) kind))"))
}

#[test]
fn base64_writes_rfc_4648s_test_vectors() {
    assert_eq!(
        encodings("(map 'base64:encode (list \"\" \"f\" \"fo\" \"foo\" \"foob\" \"fooba\" \"foobar\"))"),
        "(\"\" \"Zg==\" \"Zm8=\" \"Zm9v\" \"Zm9vYg==\" \"Zm9vYmE=\" \"Zm9vYmFy\")"
    );
    assert_eq!(encodings("(base64:encode (vector :uint8 251 255 191))"), "\"+/+/\"");
    assert_eq!(encodings("(base64:encode (vector :uint8 251 255 191 0) :url true)"), "\"-_-_AA\"");
    assert_eq!(encodings("(base64:encode \"é\")"), "\"w6k=\"");
}

#[test]
fn base64_reads_either_alphabet_padded_or_not() {
    assert_eq!(encodings("(base64:decode \"Zm9vYg==\")"), "[102 111 111 98]");
    assert_eq!(encodings("(base64:decode \"Zm9vYg\")"), "[102 111 111 98]");
    assert_eq!(encodings("(base64:decode \"-_-_AA==\" :url true)"), "[251 255 191 0]");
    assert_eq!(encodings("(base64:decode (encode \"QUI=\"))"), "[65 66]");
    assert_eq!(encodings("(type (base64:decode \"\"))"), "(vector :uint8)");
    assert_eq!(
        encodings(
            "(every? (fn (n) (let ((bytes (slice (collect (map (fn (i) (mod (* i 97) 256)) (range 0 19)) :as (vector :uint8)) :from 0 :to n)))
                               (and (= (base64:decode (base64:encode bytes)) bytes)
                                    (= (base64:decode (base64:encode bytes :url true) :url true) bytes))))
                    (range 0 20))"
        ),
        "true"
    );
}

#[test]
fn base64_refuses_what_is_not_base64_naming_the_character() {
    for (text, at) in [
        ("Zm9v\\nYg==", 5),
        ("Zm9v Yg==", 5),
        ("Zm=9", 3),
        ("Zm9vY", 5),
        ("Zm9vYg=", 7),
        ("Zm9vYg===", 7),
        ("Zm9v=", 5),
        ("QR", 2),
        ("Zm9vYh==", 6),
        ("-_8", 1),
        ("é", 1),
    ] {
        assert_eq!(
            encodings(&format!("(base64:decode \"{text}\")")),
            format!("2:1: not valid base64 at character {at}"),
            "{text}"
        );
    }
    assert_eq!(encodings("(base64:decode \"+/8\" :url true)"), "2:1: not valid base64 at character 1");
    assert_eq!(kind("(base64:decode \"*\")"), ":value");
    assert_eq!(kind("(base64:decode 3)"), ":type");
    assert_eq!(kind("(base64:encode 'a)"), ":type");
    assert_eq!(encodings("(base64:encode \"a\" :url 1)"), "2:1: not of type :boolean: 1");
}

#[test]
fn hex_writes_lowercase_and_reads_either_case() {
    assert_eq!(encodings("(hex:encode (vector :uint8 0 15 16 171 255))"), "\"000f10abff\"");
    assert_eq!(encodings("(hex:encode \"hé\")"), "\"68c3a9\"");
    assert_eq!(encodings("(hex:decode \"000F10aBfF\")"), "[0 15 16 171 255]");
    assert_eq!(encodings("(hex:decode (encode \"ff\"))"), "[255]");
    assert_eq!(encodings("(type (hex:decode \"\"))"), "(vector :uint8)");
    assert_eq!(encodings("(hex:decode \"abc\")"), "2:1: not valid hexadecimal at character 3");
    assert_eq!(encodings("(hex:decode \"0x12\")"), "2:1: not valid hexadecimal at character 2");
    assert_eq!(encodings("(hex:decode \"éa\")"), "2:1: not valid hexadecimal at character 1");
    assert_eq!(kind("(hex:decode \"g0\")"), ":value");
    assert_eq!(kind("(hex:encode 1)"), ":type");
}
