use std::borrow::Cow;

use crate::error::Fault;
use crate::gathered::{Fail, Gathered, Next, Place, Text, failed};
use crate::hash::HashSet;
use crate::layout::{Array, Maybe};
use crate::printer::{culprit, write_digits};
use crate::stepping::{self, items};
use crate::table::Table;
use crate::value::Value;
use crate::writing::data_of;

const MARK: &[u8] = b"\xef\xbb\xbf";
const WRITTEN: &str = "a string takes every write";

#[repr(C)]
pub(crate) struct Stream {
    gathered: Gathered,
    state: State,
}

#[repr(C)]
struct State {
    header: bool,
    names: Maybe<Array<Value>>,
    width: Maybe<usize>,
    first: bool,
}

pub(crate) fn parse(text: &Value, header: &Value) -> Result<Value, Fault> {
    let held = data_of(text)?;
    let pieces = held.pieces();
    let bytes: Cow<'_, [u8]> =
        if let [piece] = pieces[..] { Cow::Borrowed(piece) } else { Cow::Owned(pieces.concat()) };
    let mut state = State::new(header)?;
    let mut text = Text { bytes: &bytes, at: 0, complete: true, place: Place::START };
    let mut rows = Vec::new();
    loop {
        match state.step(&mut text) {
            Ok(Some(Next::Value(row))) => rows.push(row),
            Ok(Some(_)) => return Ok(Value::list(&rows)),
            Ok(None) => {}
            Err(fail) => return Err(failed(fail, Place::START, &bytes, Fault::NotCsv)),
        }
    }
}

impl Stream {
    pub(crate) fn new(header: &Value) -> Result<Self, Fault> {
        Ok(Self { gathered: Gathered::new(), state: State::new(header)? })
    }

    pub(crate) fn next(&mut self) -> Result<Next, Fault> {
        let state = &mut self.state;
        self.gathered.next(|text| state.step(text), Fault::NotCsv)
    }

    pub(crate) fn feed(&mut self, chunk: &Value, end: &Value) -> Result<(), Fault> {
        self.gathered.feed(chunk, end)
    }
}

impl State {
    fn new(header: &Value) -> Result<Self, Fault> {
        let header = match header {
            Value::True => true,
            Value::False => false,
            other => return Err(Fault::NotA(culprit(":boolean"), culprit(other))),
        };
        Ok(Self { header, names: Maybe::Nothing, width: Maybe::Nothing, first: true })
    }

    fn step(&mut self, text: &mut Text<'_>) -> Result<Option<Next>, Fail> {
        if self.first {
            let reached = text.bytes.len().min(MARK.len());
            if text.bytes[..reached] == MARK[..reached] && reached > 0 {
                return Err(if reached == MARK.len() || text.complete { Fail::Bad(0) } else { Fail::Short });
            }
        }
        let start = text.at;
        if start == text.bytes.len() {
            return if text.complete { Ok(Some(Next::End)) } else { Err(Fail::Short) };
        }
        let (fields, after) = record(text.bytes, start, text.complete)?;
        let width = *self.width.get().unwrap_or(&fields.len());
        self.width = Maybe::Just(width);
        if fields.len() != width {
            let line = text.place.after(&text.bytes[..start]).line;
            return Err(Fail::Fault(Fault::WrongFieldsAt(line, fields.len(), width)));
        }
        text.at = after;
        self.first = false;
        if !self.header {
            return Ok(Some(Next::Value(Value::listed(fields.into_iter().map(Value::string).collect::<Vec<_>>()))));
        }
        let Some(names) = self.names.get() else {
            let mut seen = HashSet::default();
            if let Some(twice) = fields.iter().find(|name| !seen.insert(name.as_str())) {
                return Err(Fail::Fault(Fault::ColumnTwice(culprit(Value::string(twice.as_str())))));
            }
            self.names = Maybe::Just(fields.into_iter().map(Value::string).collect());
            return Ok(None);
        };
        let mut table = Table::sized(width);
        for (name, field) in names.iter().zip(fields) {
            table.insert(name.clone(), Value::string(field)).map_err(Fail::Fault)?;
        }
        Ok(Some(Next::Value(Value::table(table))))
    }
}

fn checked(bytes: &[u8], from: usize, to: usize) -> Result<&str, Fail> {
    str::from_utf8(&bytes[from..to]).map_err(|error| Fail::Bad(from + error.valid_up_to()))
}

fn record(bytes: &[u8], start: usize, complete: bool) -> Result<(Vec<String>, usize), Fail> {
    let mut fields = Vec::new();
    let mut at = start;
    loop {
        let field = if bytes.get(at) == Some(&b'"') {
            let open = at;
            let mut field = String::new();
            let mut run = at + 1;
            at += 1;
            loop {
                match bytes.get(at) {
                    None => return Err(if complete { Fail::Bad(open) } else { Fail::Short }),
                    Some(b'"') if bytes.get(at + 1) == Some(&b'"') => {
                        field.push_str(checked(bytes, run, at + 1)?);
                        at += 2;
                        run = at;
                    }
                    Some(b'"') => {
                        field.push_str(checked(bytes, run, at)?);
                        at += 1;
                        break;
                    }
                    Some(0) => return Err(Fail::Bad(at)),
                    Some(_) => at += 1,
                }
            }
            field
        } else {
            let from = at;
            while let Some(&byte) = bytes.get(at) {
                match byte {
                    b',' | b'\n' | b'\r' => break,
                    b'"' | 0 => return Err(Fail::Bad(at)),
                    _ => at += 1,
                }
            }
            if at == bytes.len() && !complete {
                return Err(Fail::Short);
            }
            checked(bytes, from, at)?.to_owned()
        };
        fields.push(field);
        match bytes.get(at) {
            Some(b',') => at += 1,
            Some(b'\n') => return Ok((fields, at + 1)),
            Some(b'\r') if bytes.get(at + 1) == Some(&b'\n') => return Ok((fields, at + 2)),
            Some(b'\r') if at + 1 == bytes.len() && !complete => return Err(Fail::Short),
            Some(_) => return Err(Fail::Bad(at)),
            None if complete => return Ok((fields, at)),
            None => return Err(Fail::Short),
        }
    }
}

pub(crate) fn string(rows: &Value) -> Result<Value, Fault> {
    let mut out = String::new();
    let mut width = None;
    for (place, row) in items(rows).enumerate() {
        let row = row?;
        let fields: Vec<Value> = match row {
            Value::Empty | Value::Cons(_) => items(row).owned()?,
            Value::Vector(stamp, vector) => stepping::values(&vector.at(*stamp))?,
            other => return Err(Fault::NotA(culprit(":list or :vector"), culprit(other))),
        };
        if fields.is_empty() {
            return Err(Fault::RowWithoutFields(culprit(row)));
        }
        let width = *width.get_or_insert(fields.len());
        if fields.len() != width {
            return Err(Fault::WrongFieldsIn(place + 1, fields.len(), width));
        }
        for (at, field) in fields.iter().enumerate() {
            if at > 0 {
                out.push(',');
            }
            written(&mut out, field, width == 1)?;
        }
        out.push_str("\r\n");
    }
    Ok(Value::string(out))
}

fn written(out: &mut String, field: &Value, alone: bool) -> Result<(), Fault> {
    let mut digits = String::new();
    let held = field.as_text();
    let text = match field {
        Value::String(..) => held.as_deref().expect("a string holds text"),
        Value::Symbol(symbol) | Value::Keyword(symbol) => symbol.name(),
        Value::Integer(_) | Value::Big(_) | Value::Float(_) | Value::Float32(_) => {
            write_digits(field, &mut digits).expect(WRITTEN);
            &digits
        }
        other => return Err(Fault::NotACsvField(culprit(other))),
    };
    if text.contains('\0') {
        return Err(Fault::HoldsNul(culprit(field)));
    }
    if text.contains([',', '"', '\r', '\n']) || (alone && text.is_empty()) {
        out.push('"');
        out.push_str(&text.replace('"', "\"\""));
        out.push('"');
    } else {
        out.push_str(text);
    }
    Ok(())
}
