use super::load;

fn url(text: &str) -> String {
    load(&format!("(require (ashly url))\n{text}"))
}

fn kind(call: &str) -> String {
    url(&format!("(try {call} (fn (e kind) kind))"))
}

#[test]
fn parse_takes_a_url_apart_into_rfc_3986s_parts() {
    assert_eq!(
        url("(url:parse \"HTTPS://user:pw@Example.COM:8080/a%2Fb/c?q=1&x=a+b%21&q=2&flag#frag\")"),
        "{:scheme \"https\" :user \"user:pw\" :host \"example.com\" :port 8_080 :path \"/a%2Fb/c\" :query \"q=1&x=a+b%21&q=2&flag\" :fields ((\"q\" \"1\") (\"x\" \"a b!\") (\"q\" \"2\") (\"flag\" \"\")) :fragment \"frag\"}"
    );
    for (text, key, wanted) in [
        ("https://example.com", ":port", "443"),
        ("http://example.com", ":port", "80"),
        ("wss://example.com", ":port", "443"),
        ("gopher://example.com", ":port", "false"),
        ("http://[::1]:81/x", ":host", "\"::1\""),
        ("http://[::1]:81/x", ":port", "81"),
        ("/relative/path?x", ":scheme", "\"\""),
        ("/relative/path?x", ":path", "\"/relative/path\""),
        ("mailto:a@b.c", ":path", "\"a@b.c\""),
        ("http://h/?a=1&b&a=3", ":fields", "((\"a\" \"1\") (\"b\" \"\") (\"a\" \"3\"))"),
    ] {
        assert_eq!(url(&format!("(get (url:parse {text:?}) {key})")), wanted, "{text} {key}");
    }
    assert_eq!(url("(get (get (url:parse \"http://h/?a=1&a=3\") :fields) \"a\")"), "\"1\"");
}

#[test]
fn parse_refuses_a_port_past_65535_and_a_host_outside_ascii() {
    for (call, wanted) in [
        ("(url:parse \"http://h:99999/\")", "not a port: \"99999\""),
        ("(url:parse \"http://h:8x/\")", "not a port: \"8x\""),
        ("(url:parse \"http://h\u{e9}llo.com/\")", "not an ASCII host: \"h\u{e9}llo.com\""),
        ("(url:parse 3)", "not of type :string: 3"),
    ] {
        assert_eq!(url(call), format!("2:1: {wanted}"), "{call}");
    }
    assert_eq!(kind("(url:parse \"http://h:99999/\")"), ":value");
}

#[test]
fn parse_refuses_every_host_rfc_3986_refuses() {
    for written in [
        "\"http://[::1]evil.example/x\"",
        "\"http://ex ample.com/\"",
        "\"http://[::1\"",
        "\"http://a<b/\"",
        "\"http://[not-an-address]/\"",
        "\"http://[fe80::1%25en0]/\"",
    ] {
        let call = format!("(url:parse {written})");
        assert_eq!(url(&call), format!("2:1: not a URL: {written}"), "{call}");
        assert_eq!(kind(&call), ":value", "{call}");
    }
    let tabbed = "(url:parse (string \"http://a\" (character 9) \"b/\"))";
    assert_eq!(url(tabbed), "2:1: not a URL: \"http://a\tb/\"");
    for (written, host) in [
        ("http://[::1]:8080/x", "(\"::1\" 8_080)"),
        ("http://[v1.fe80::a+en1]/", "(\"v1.fe80::a+en1\" 80)"),
        ("http://Ex%41mple.COM:81/", "(\"ex%41mple.com\" 81)"),
        ("http://a!$&'()*+,;=-._~b/", "(\"a!$&'()*+,;=-._~b\" 80)"),
    ] {
        assert_eq!(url(&format!("(let ((p (url:parse {written:?}))) (list (get p :host) (get p :port)))")), host);
    }
}

#[test]
fn resolve_gives_what_rfc_3986s_examples_give() {
    for (relative, wanted) in [
        ("g:h", "g:h"),
        ("g", "http://a/b/c/g"),
        ("./g", "http://a/b/c/g"),
        ("g/", "http://a/b/c/g/"),
        ("/g", "http://a/g"),
        ("//g", "http://g"),
        ("?y", "http://a/b/c/d;p?y"),
        ("g?y", "http://a/b/c/g?y"),
        ("#s", "http://a/b/c/d;p?q#s"),
        ("g#s", "http://a/b/c/g#s"),
        ("g?y#s", "http://a/b/c/g?y#s"),
        (";x", "http://a/b/c/;x"),
        ("g;x", "http://a/b/c/g;x"),
        ("g;x?y#s", "http://a/b/c/g;x?y#s"),
        ("", "http://a/b/c/d;p?q"),
        (".", "http://a/b/c/"),
        ("./", "http://a/b/c/"),
        ("..", "http://a/b/"),
        ("../", "http://a/b/"),
        ("../g", "http://a/b/g"),
        ("../..", "http://a/"),
        ("../../", "http://a/"),
        ("../../g", "http://a/g"),
        ("../../../g", "http://a/g"),
        ("../../../../g", "http://a/g"),
        ("/./g", "http://a/g"),
        ("/../g", "http://a/g"),
        ("g.", "http://a/b/c/g."),
        (".g", "http://a/b/c/.g"),
        ("g..", "http://a/b/c/g.."),
        ("..g", "http://a/b/c/..g"),
        ("./../g", "http://a/b/g"),
        ("./g/.", "http://a/b/c/g/"),
        ("g/./h", "http://a/b/c/g/h"),
        ("g/../h", "http://a/b/c/h"),
        ("g;x=1/./y", "http://a/b/c/g;x=1/y"),
        ("g;x=1/../y", "http://a/b/c/y"),
        ("g?y/./x", "http://a/b/c/g?y/./x"),
        ("g?y/../x", "http://a/b/c/g?y/../x"),
        ("g#s/./x", "http://a/b/c/g#s/./x"),
        ("g#s/../x", "http://a/b/c/g#s/../x"),
        ("http:g", "http:g"),
    ] {
        assert_eq!(
            url(&format!("(url:resolve \"http://a/b/c/d;p?q\" {relative:?})")),
            format!("{wanted:?}"),
            "{relative}"
        );
    }
    assert_eq!(url("(url:resolve \"relative\" \"x\")"), "2:1: not an absolute URL: \"relative\"");
}

#[test]
fn encode_decode_and_query_write_text_into_urls_and_back() {
    for (call, wanted) in [
        ("(url:encode \"a b/\u{e7}~-._\")", "\"a%20b%2F%C3%A7~-._\""),
        ("(url:decode \"a%20b%2f%C3%A7\")", "\"a b/\u{e7}\""),
        ("(url:decode \"a+b\")", "\"a+b\""),
        ("(url:query {\"q\" \"a b&c\" :n 3})", "\"q=a+b%26c&n=3\""),
        ("(url:query (get (url:parse \"?x=1&y=2&x=3\") :fields))", "\"x=1&y=2&x=3\""),
        ("(url:query {})", "\"\""),
    ] {
        assert_eq!(url(call), wanted, "{call}");
    }
    for (call, wanted) in [
        ("(url:decode \"%zz\")", "not a percent escape: \"%zz\""),
        ("(url:decode \"50%\")", "not a percent escape: \"%\""),
        ("(url:decode \"a%+Ab\")", "not a percent escape: \"%+A\""),
        ("(url:decode \"a%-1b\")", "not a percent escape: \"%-1\""),
        ("(url:decode \"%ff\")", "not valid UTF-8: [255]"),
    ] {
        assert_eq!(url(call), format!("2:1: {wanted}"), "{call}");
        assert_eq!(kind(call), ":value", "{call}");
    }
}
