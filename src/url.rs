use crate::layout::Ref;
use std::fmt::Write as _;
use std::net::Ipv6Addr;

use crate::error::Fault;
use crate::mappings::pairs;
use crate::printer::culprit;
use crate::stepping;
use crate::strings::string;
use crate::table::Table;
use crate::value::{Symbol, Symbols, Value};
use crate::vector::{Element, Item, Vector};

#[derive(Clone, Copy)]
#[repr(u8)]
pub(crate) enum Url {
    Parse,
    Resolve,
    Encode,
    Decode,
    Query,
}

#[derive(Clone, Default)]
struct Reference {
    scheme: Option<String>,
    authority: Option<String>,
    path: String,
    query: Option<String>,
    fragment: Option<String>,
}

impl Url {
    pub(crate) fn arity(self) -> (usize, Option<usize>) {
        match self {
            Self::Resolve => (2, Some(2)),
            _ => (1, Some(1)),
        }
    }
}

pub(crate) fn compute(url: Url, name: &Symbol, arguments: &[Value], symbols: &mut Symbols) -> Result<Value, Fault> {
    match (url, arguments) {
        (Url::Parse, [text]) => parse(&text_of(text)?, symbols),
        (Url::Resolve, [base, relative]) => resolve(&text_of(base)?, &text_of(relative)?),
        (Url::Encode, [text]) => Ok(text_value(encoded(text_of(text)?.as_bytes(), false))),
        (Url::Decode, [text]) => decoded(&text_of(text)?, false).map(text_value),
        (Url::Query, [mapping]) => query(mapping),
        _ => Err(Fault::ArgumentCount(culprit(name))),
    }
}

fn text_of(value: &Value) -> Result<Ref<'_, str>, Fault> {
    value.as_text().ok_or_else(|| Fault::NotAString(culprit(value)))
}

fn text_value(text: String) -> Value {
    Value::string(text)
}

fn split(text: &str) -> Reference {
    let mut rest = text;
    let mut reference = Reference::default();
    if let Some(colon) = rest.find(':')
        && rest[..colon].chars().next().is_some_and(|first| first.is_ascii_alphabetic())
        && rest[..colon].chars().all(|unit| unit.is_ascii_alphanumeric() || "+-.".contains(unit))
    {
        reference.scheme = Some(rest[..colon].to_owned());
        rest = &rest[colon + 1..];
    }
    if let Some(at) = rest.find('#') {
        reference.fragment = Some(rest[at + 1..].to_owned());
        rest = &rest[..at];
    }
    if let Some(at) = rest.find('?') {
        reference.query = Some(rest[at + 1..].to_owned());
        rest = &rest[..at];
    }
    if let Some(after) = rest.strip_prefix("//") {
        let end = after.find('/').unwrap_or(after.len());
        reference.authority = Some(after[..end].to_owned());
        rest = &after[end..];
    }
    rest.clone_into(&mut reference.path);
    reference
}

pub(crate) fn port_for(scheme: &str) -> Option<u16> {
    match scheme {
        "http" | "ws" => Some(80),
        "https" | "wss" => Some(443),
        "ftp" => Some(21),
        _ => None,
    }
}

pub(crate) struct Located {
    pub(crate) scheme: String,
    pub(crate) user: String,
    pub(crate) host: String,
    pub(crate) port: Option<u16>,
    pub(crate) path: String,
    pub(crate) query: String,
    pub(crate) fragment: String,
}

pub(crate) fn located(text: &str) -> Result<Located, Fault> {
    let reference = split(text);
    let scheme = reference.scheme.as_deref().unwrap_or("").to_ascii_lowercase();
    let authority = reference.authority.as_deref().unwrap_or("");
    let (user, place) = authority.rsplit_once('@').unwrap_or(("", authority));
    let not_a_url = || Fault::NotAUrl(culprit(text_value(text.to_owned())));
    let (host, port) = if let Some(inner) = place.strip_prefix('[') {
        let (host, after) = inner.split_once(']').ok_or_else(not_a_url)?;
        let port = if after.is_empty() { after } else { after.strip_prefix(':').ok_or_else(not_a_url)? };
        if host.parse::<Ipv6Addr>().is_err() && !future(host) {
            return Err(not_a_url());
        }
        (host.to_owned(), port)
    } else {
        let (host, port) = place.split_once(':').unwrap_or((place, ""));
        if host.is_ascii() && !registered(host) {
            return Err(not_a_url());
        }
        (host.to_ascii_lowercase(), port)
    };
    if !host.is_ascii() {
        return Err(Fault::NotAsciiHost(culprit(Value::string(host))));
    }
    let port = match port {
        "" => port_for(&scheme),
        written if written.bytes().all(|digit| digit.is_ascii_digit()) => {
            Some(written.parse::<u16>().map_err(|_| Fault::NotAPort(culprit(text_value(written.to_owned()))))?)
        }
        written => return Err(Fault::NotAPort(culprit(text_value(written.to_owned())))),
    };
    Ok(Located {
        scheme,
        user: user.to_owned(),
        host,
        port,
        path: reference.path,
        query: reference.query.unwrap_or_default(),
        fragment: reference.fragment.unwrap_or_default(),
    })
}

fn registered(host: &str) -> bool {
    let bytes = host.as_bytes();
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        let length = match byte {
            b'%' if bytes.get(at + 1..at + 3).is_some_and(|digits| digits.iter().all(u8::is_ascii_hexdigit)) => 3,
            b'-' | b'.' | b'_' | b'~' | b'!' | b'$' | b'&' | b'\'' | b'(' | b')' | b'*' | b'+' | b',' | b';' | b'=' => {
                1
            }
            _ if byte.is_ascii_alphanumeric() => 1,
            _ => return false,
        };
        at += length;
    }
    true
}

fn future(host: &str) -> bool {
    let Some(rest) = host.strip_prefix(['v', 'V']) else { return false };
    let Some((version, address)) = rest.split_once('.') else { return false };
    let allowed = |byte: u8| byte.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:".contains(&byte);
    !version.is_empty()
        && version.bytes().all(|byte| byte.is_ascii_hexdigit())
        && !address.is_empty()
        && address.bytes().all(allowed)
}

fn parse(text: &str, symbols: &mut Symbols) -> Result<Value, Fault> {
    let located = located(text)?;
    let fields = fields(&located.query)?;
    let entries = [
        ("scheme", text_value(located.scheme)),
        ("user", text_value(located.user)),
        ("host", text_value(located.host)),
        ("port", located.port.map_or(Value::False, |port| Value::Integer(port.into()))),
        ("path", text_value(located.path)),
        ("query", text_value(located.query)),
        ("fields", fields),
        ("fragment", text_value(located.fragment)),
    ];
    let mut table = Table::sized(entries.len());
    for (key, value) in entries {
        table.insert(Value::Keyword(symbols.keyword(key)), value)?;
    }
    Ok(Value::table(table))
}

fn fields(query: &str) -> Result<Value, Fault> {
    let mut fields = Vec::new();
    for field in query.split('&').filter(|field| !field.is_empty()) {
        let (name, value) = field.split_once('=').unwrap_or((field, ""));
        let pair = [text_value(decoded(name, true)?), text_value(decoded(value, true)?)];
        fields.push(Value::listed(pair));
    }
    Ok(Value::listed(fields))
}

fn decoded(text: &str, form: bool) -> Result<String, Fault> {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'%' => {
                let escape = bytes
                    .get(at + 1..at + 3)
                    .filter(|digits| digits.iter().all(u8::is_ascii_hexdigit))
                    .and_then(|digits| str::from_utf8(digits).ok());
                let Some(byte) = escape.and_then(|digits| u8::from_str_radix(digits, 16).ok()) else {
                    let end = (at + 3).min(bytes.len());
                    let written = String::from_utf8_lossy(&bytes[at..end]).into_owned();
                    return Err(Fault::NotAnEscape(culprit(text_value(written))));
                };
                decoded.push(byte);
                at += 3;
            }
            b'+' if form => {
                decoded.push(b' ');
                at += 1;
            }
            byte => {
                decoded.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8(decoded).map_err(|error| {
        let bytes = Vector::of_bytes(&Item::Number(Element::Uint8), &error.into_bytes());
        Fault::NotText(culprit(Value::vector(bytes)))
    })
}

fn encoded(bytes: &[u8], form: bool) -> String {
    let mut encoded = String::with_capacity(bytes.len());
    for &byte in bytes {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => encoded.push(char::from(byte)),
            b' ' if form => encoded.push('+'),
            _ => {
                let _ = write!(encoded, "%{byte:02X}");
            }
        }
    }
    encoded
}

fn query(mapping: &Value) -> Result<Value, Fault> {
    let mut written = Vec::new();
    for pair in stepping::items(&pairs(mapping)?) {
        let parts = stepping::items(pair?).owned()?;
        let [key, value] = parts.as_slice() else { continue };
        let text = |part: &Value| -> Result<String, Fault> {
            match string(std::slice::from_ref(part))? {
                Value::String(stamp, text) => Ok(encoded(text.text(stamp).as_bytes(), true)),
                _ => unreachable!("string gives a string"),
            }
        };
        written.push(format!("{}={}", text(key)?, text(value)?));
    }
    Ok(text_value(written.join("&")))
}

fn resolve(base: &str, relative: &str) -> Result<Value, Fault> {
    let base = split(base);
    if base.scheme.is_none() {
        return Err(Fault::NotAbsolute(culprit(text_value(recomposed(&base)))));
    }
    let relative = split(relative);
    let mut target = Reference { fragment: relative.fragment.clone(), ..Reference::default() };
    if relative.scheme.is_some() {
        target.scheme = relative.scheme;
        target.authority = relative.authority;
        target.path = without_dots(&relative.path);
        target.query = relative.query;
    } else {
        if relative.authority.is_some() {
            target.authority = relative.authority;
            target.path = without_dots(&relative.path);
            target.query = relative.query;
        } else {
            if relative.path.is_empty() {
                target.path.clone_from(&base.path);
                target.query = relative.query.or(base.query);
            } else {
                target.path = if relative.path.starts_with('/') {
                    without_dots(&relative.path)
                } else {
                    without_dots(&merged(&base, &relative.path))
                };
                target.query = relative.query;
            }
            target.authority = base.authority;
        }
        target.scheme = base.scheme;
    }
    Ok(text_value(recomposed(&target)))
}

fn merged(base: &Reference, path: &str) -> String {
    if base.authority.is_some() && base.path.is_empty() {
        return format!("/{path}");
    }
    match base.path.rfind('/') {
        Some(at) => format!("{}{path}", &base.path[..=at]),
        None => path.to_owned(),
    }
}

fn without_dots(path: &str) -> String {
    let mut input = path;
    let mut output = String::with_capacity(path.len());
    while !input.is_empty() {
        if let Some(rest) = input.strip_prefix("../").or_else(|| input.strip_prefix("./")) {
            input = rest;
        } else if input.starts_with("/./") {
            input = &input[2..];
        } else if input == "/." {
            input = "/";
        } else if input.starts_with("/../") || input == "/.." {
            input = if input == "/.." { "/" } else { &input[3..] };
            output.truncate(output.rfind('/').unwrap_or(0));
        } else if input == "." || input == ".." {
            input = "";
        } else {
            let start = usize::from(input.starts_with('/'));
            let end = input[start..].find('/').map_or(input.len(), |at| at + start);
            output.push_str(&input[..end]);
            input = &input[end..];
        }
    }
    output
}

fn recomposed(reference: &Reference) -> String {
    let mut text = String::new();
    if let Some(scheme) = &reference.scheme {
        text.push_str(scheme);
        text.push(':');
    }
    if let Some(authority) = &reference.authority {
        text.push_str("//");
        text.push_str(authority);
    }
    text.push_str(&reference.path);
    if let Some(query) = &reference.query {
        text.push('?');
        text.push_str(query);
    }
    if let Some(fragment) = &reference.fragment {
        text.push('#');
        text.push_str(fragment);
    }
    text
}
