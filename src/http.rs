use std::fmt::Write as _;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::Fault;
use crate::printer::culprit;
use crate::stepping::{Stopped, items};
use crate::value::{Symbol, Value};
use crate::vector::{Element, Item, Vector};
use crate::writing::data_of;

#[derive(Clone, Copy)]
pub(crate) enum Http {
    Text,
    Line,
    Length,
    Target,
    Date,
}

impl Http {
    pub(crate) fn arity(self) -> (usize, Option<usize>) {
        match self {
            Self::Target | Self::Line => (2, Some(2)),
            Self::Date => (0, Some(0)),
            _ => (1, Some(1)),
        }
    }
}

pub(crate) fn compute(http: Http, name: &Symbol, arguments: &[Value]) -> Result<Value, Fault> {
    match (http, arguments) {
        (Http::Text, [chunks]) => text(joined(items(chunks))?),
        (Http::Line, [held, chunk]) => line(held, chunk),
        (Http::Length, [data]) => {
            let length: usize = data_of(data)?.pieces().iter().map(|piece| piece.len()).sum();
            Ok(Value::Integer(i64::try_from(length).unwrap_or(i64::MAX)))
        }
        (Http::Target, [path, query]) => Ok(target(path, query)),
        (Http::Date, []) => Ok(Value::string(date(SystemTime::now()))),
        _ => Err(Fault::ArgumentCount(culprit(name))),
    }
}

fn joined<'a>(chunks: impl Iterator<Item = Result<&'a Value, Stopped>>) -> Result<Vec<u8>, Fault> {
    let mut bytes = Vec::new();
    for chunk in chunks {
        for piece in data_of(chunk?)?.pieces() {
            bytes.extend_from_slice(piece);
        }
    }
    Ok(bytes)
}

fn text(bytes: Vec<u8>) -> Result<Value, Fault> {
    match String::from_utf8(bytes) {
        Ok(text) => Ok(Value::string(text)),
        Err(error) => {
            let bytes = Vector::of_bytes(&Item::Number(Element::Uint8), &error.into_bytes());
            Err(Fault::NotText(culprit(Value::vector(bytes))))
        }
    }
}

fn line(held: &Value, chunk: &Value) -> Result<Value, Fault> {
    let chunk = data_of(chunk)?.pieces().concat();
    let Some(at) = chunk.iter().position(|&byte| byte == b'\n') else { return Ok(Value::False) };
    let held = items(held).collect::<Result<Vec<_>, _>>()?;
    let mut line = joined(held.into_iter().rev().map(Ok))?;
    line.extend_from_slice(&chunk[..at]);
    line.pop_if(|last| *last == b'\r');
    let rest = Vector::of_bytes(&Item::Number(Element::Uint8), &chunk[at + 1..]);
    Ok(Value::listed([text(line)?, Value::vector(rest)]))
}

fn target(path: &Value, query: &Value) -> Value {
    let text = |value: &Value| match value {
        Value::String(stamp, text) => text.text(*stamp).to_owned(),
        _ => String::new(),
    };
    Value::string(request_target(&text(path), &text(query)))
}

pub(crate) fn request_target(path: &str, query: &str) -> String {
    let mut written = escape(path, "/");
    if written.is_empty() {
        written.push('/');
    }
    let query = escape(query, "/?");
    if !query.is_empty() {
        written.push('?');
        written.push_str(&query);
    }
    written
}

fn escape(text: &str, more: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for &byte in text.as_bytes() {
        let kept =
            byte.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@%".contains(&byte) || more.as_bytes().contains(&byte);
        if kept {
            escaped.push(char::from(byte));
        } else {
            let _ = write!(escaped, "%{byte:02X}");
        }
    }
    escaped
}

fn date(now: SystemTime) -> String {
    let seconds = now.duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs());
    let (days, time) = (seconds / 86_400, seconds % 86_400);
    let weekday = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"][usize::try_from(days % 7).unwrap_or(0)];
    let shifted = days + 719_468;
    let era = shifted / 146_097;
    let day_of_era = shifted - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 { month_index + 3 } else { month_index - 9 };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    let names = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let month = names[usize::try_from(month - 1).unwrap_or(0)];
    format!("{weekday}, {day:02} {month} {year} {:02}:{:02}:{:02} GMT", time / 3_600, time / 60 % 60, time % 60)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::{date, line};
    use crate::value::Value;

    #[test]
    fn a_date_is_written_as_http_writes_one() {
        assert_eq!(date(UNIX_EPOCH), "Thu, 01 Jan 1970 00:00:00 GMT");
        assert_eq!(date(UNIX_EPOCH + Duration::from_secs(784_111_777)), "Sun, 06 Nov 1994 08:49:37 GMT");
        assert_eq!(date(UNIX_EPOCH + Duration::from_hours(264_384)), "Tue, 29 Feb 2000 00:00:00 GMT");
        assert_eq!(date(UNIX_EPOCH + Duration::from_hours(499_008)), "Sat, 05 Dec 2026 00:00:00 GMT");
    }

    #[test]
    fn a_line_is_searched_for_in_the_newest_chunk_alone() {
        let found = |held: &[&str], chunk: &str| {
            let held = Value::listed(held.iter().map(|&one| Value::string(one.to_owned())));
            line(&held, &Value::string(chunk.to_owned())).unwrap().to_string()
        };
        assert_eq!(found(&["on", "held\n"], "ly\r\nnext\n"), "(\"held\nonly\" [110 101 120 116 10])");
        assert_eq!(found(&["held\n"], "more"), "false");
        assert_eq!(found(&["line\r"], "\nnext"), "(\"line\" [110 101 120 116])");
    }
}
