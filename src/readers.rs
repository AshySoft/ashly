use std::fs::File;
use std::io::{self, BufRead, BufReader, Read};
use std::path::PathBuf;

use crate::buffer::unended;
use crate::compression;
use crate::csv;
use crate::error::Fault;
use crate::gathered::Next;
use crate::grants::{Access, Follow, Reach};
use crate::hashes;
use crate::http;
use crate::json;
use crate::net::{self, Handle};
use crate::outside::{path_of, shown};
use crate::printer::culprit;
use crate::system;
use crate::value::{Symbol, Value};
use crate::vector::{Element, Item, Vector};
use crate::yaml;

const BUFFER: usize = 65_536;

#[derive(Clone, Copy)]
pub(crate) enum Reading {
    FileReader,
    FileLine,
    FileChunk,
    LineReader,
    JsonParse,
    JsonString,
    JsonReader,
    CsvParse,
    CsvString,
    CsvReader,
    YamlReader,
    HashStart,
    HashFeed,
    HashEnd,
    Decoder,
    Encoder,
    EncoderFeed,
    EncoderEnd,
    Next,
    Feed,
}

pub(crate) enum Reader {
    File(Box<FileReader>),
    Lines(Box<http::Lines>),
    Json(Box<json::Stream>),
    Csv(Box<csv::Stream>),
    Yaml(Box<yaml::Stream>),
    Hash(Box<hashes::State>),
    Decoder(Box<compression::Decoder>),
    Encoder(Box<compression::Encoder>),
}

pub(crate) struct FileReader {
    path: PathBuf,
    file: Option<BufReader<File>>,
}

impl Reading {
    pub(crate) fn arity(self) -> (usize, Option<usize>) {
        match self {
            Self::FileReader
            | Self::JsonParse
            | Self::JsonReader
            | Self::CsvString
            | Self::CsvReader
            | Self::HashStart
            | Self::HashEnd
            | Self::Decoder
            | Self::EncoderEnd => (1, Some(1)),
            Self::Feed => (3, Some(3)),
            Self::LineReader | Self::YamlReader => (0, Some(0)),
            _ => (2, Some(2)),
        }
    }
}

pub(crate) fn compute(reading: Reading, name: &Symbol, arguments: &[Value], reach: &Reach) -> Result<Value, Fault> {
    match (reading, arguments) {
        (Reading::FileReader, [path]) => {
            let file = FileReader { path: path_of(path)?.into_owned(), file: None };
            Ok(Handle::reader(culprit(path).to_string(), Reader::File(Box::new(file))))
        }
        (Reading::FileLine, [reader, end]) => item(reader, end, |file| file.line(reach)),
        (Reading::FileChunk, [reader, end]) => item(reader, end, |file| file.chunk(reach)),
        (Reading::LineReader, []) => Ok(Handle::reader("lines".to_owned(), Reader::Lines(Box::default()))),
        (Reading::JsonParse, [text]) => json::parse(text),
        (Reading::JsonString, [value, indent]) => json::string(value, indent),
        (Reading::JsonReader, [at]) => {
            Ok(Handle::reader("json".to_owned(), Reader::Json(Box::new(json::Stream::new(at)?))))
        }
        (Reading::CsvParse, [text, header]) => csv::parse(text, header),
        (Reading::CsvString, [rows]) => csv::string(rows),
        (Reading::CsvReader, [header]) => {
            Ok(Handle::reader("csv".to_owned(), Reader::Csv(Box::new(csv::Stream::new(header)?))))
        }
        (Reading::YamlReader, []) => Ok(Handle::reader("yaml".to_owned(), Reader::Yaml(Box::new(yaml::Stream::new())))),
        (Reading::HashStart, [name]) => {
            let state = hashes::of(name)?;
            Ok(Handle::reader(culprit(name).to_string(), Reader::Hash(Box::new(state))))
        }
        (Reading::HashFeed, [state, chunk]) => {
            hashing(state, |hashed| hashed.feed(chunk))??;
            Ok(Value::Empty)
        }
        (Reading::HashEnd, [state]) => {
            let digest = hashing(state, hashes::State::end)?;
            net::close_reader(state);
            Ok(digest)
        }
        (Reading::Decoder, [format]) => Ok(Handle::reader(
            culprit(format).to_string(),
            Reader::Decoder(Box::new(compression::Decoder::new(format))),
        )),
        (Reading::Encoder, [format, level]) => {
            let encoder = compression::Encoder::new(format, level)?;
            Ok(Handle::reader(culprit(format).to_string(), Reader::Encoder(Box::new(encoder))))
        }
        (Reading::EncoderFeed, [state, chunk]) => {
            encoding(state, |encoder| encoder.feed(chunk))??;
            Ok(Value::Empty)
        }
        (Reading::EncoderEnd, [state]) => {
            let written = encoding(state, compression::Encoder::end)?;
            net::close_reader(state);
            Ok(written)
        }
        (Reading::Next, [reader, end]) => match net::reading(reader, Reader::next)? {
            None => Ok(end.clone()),
            Some(Ok(Next::Value(value))) => Ok(value),
            Some(Ok(Next::Need)) => Ok(reader.clone()),
            Some(Ok(Next::End)) => {
                net::close_reader(reader);
                Ok(end.clone())
            }
            Some(Err(fault)) => Err(fault),
        },
        (Reading::Feed, [reader, chunk, end]) => {
            net::reading(reader, |held| held.feed(chunk, end))?.transpose()?;
            Ok(Value::Empty)
        }
        _ => Err(Fault::ArgumentCount(culprit(name))),
    }
}

fn hashing<T>(state: &Value, work: impl FnOnce(&mut hashes::State) -> T) -> Result<T, Fault> {
    let worked = net::reading(state, |held| match held {
        Reader::Hash(hashed) => Ok(work(hashed)),
        _ => Err(Fault::NotA(culprit(":reader"), culprit(state))),
    })?;
    worked.ok_or_else(|| Fault::Closed(culprit(state)))?
}

fn encoding<T>(state: &Value, work: impl FnOnce(&mut compression::Encoder) -> T) -> Result<T, Fault> {
    let worked = net::reading(state, |held| match held {
        Reader::Encoder(encoder) => Ok(work(encoder)),
        _ => Err(Fault::NotA(culprit(":reader"), culprit(state))),
    })?;
    worked.ok_or_else(|| Fault::Closed(culprit(state)))?
}

fn item(
    reader: &Value,
    end: &Value,
    read: impl FnOnce(&mut FileReader) -> Result<Option<Value>, Fault>,
) -> Result<Value, Fault> {
    let read = net::reading(reader, |held| match held {
        Reader::File(file) => read(file),
        Reader::Lines(_)
        | Reader::Json(_)
        | Reader::Csv(_)
        | Reader::Yaml(_)
        | Reader::Hash(_)
        | Reader::Decoder(_)
        | Reader::Encoder(_) => Err(Fault::NotA(culprit(":reader"), culprit(reader))),
    })?;
    if let Some(item) = read.transpose()?.flatten() {
        return Ok(item);
    }
    net::close_reader(reader);
    Ok(end.clone())
}

impl Reader {
    fn next(&mut self) -> Result<Next, Fault> {
        match self {
            Self::Lines(lines) => lines.next(),
            Self::Json(stream) => stream.next(),
            Self::Csv(stream) => stream.next(),
            Self::Yaml(stream) => stream.next(),
            Self::Decoder(decoder) => decoder.next(),
            Self::File(_) | Self::Hash(_) | Self::Encoder(_) => Err(Fault::NotA(culprit(":reader"), culprit("a file"))),
        }
    }

    fn feed(&mut self, chunk: &Value, end: &Value) -> Result<(), Fault> {
        match self {
            Self::Lines(lines) => lines.feed(chunk, end),
            Self::Json(stream) => stream.feed(chunk, end),
            Self::Csv(stream) => stream.feed(chunk, end),
            Self::Yaml(stream) => stream.feed(chunk, end),
            Self::Decoder(decoder) => decoder.feed(chunk, end),
            Self::File(_) | Self::Hash(_) | Self::Encoder(_) => Err(Fault::NotA(culprit(":reader"), culprit("a file"))),
        }
    }
}

impl FileReader {
    fn opened(&mut self, reach: &Reach) -> Result<&mut BufReader<File>, Fault> {
        if self.file.is_none() {
            let cannot = |error| Fault::CannotRead(shown(&self.path), error);
            let file =
                File::open(reach.path(&self.path, Access::Read, Follow::Links).map_err(cannot)?).map_err(cannot)?;
            if file.metadata().map_err(cannot)?.is_dir() {
                return Err(cannot(system::is_a_directory()));
            }
            self.file = Some(BufReader::with_capacity(BUFFER, file));
        }
        Ok(self.file.as_mut().expect("a file was opened"))
    }

    fn cannot(&self, error: io::Error) -> Fault {
        Fault::CannotRead(shown(&self.path), error)
    }

    fn line(&mut self, reach: &Reach) -> Result<Option<Value>, Fault> {
        let mut bytes = Vec::new();
        let read = self.opened(reach)?.read_until(b'\n', &mut bytes).map_err(|error| self.cannot(error))?;
        if read == 0 {
            return Ok(None);
        }
        match String::from_utf8(unended(bytes)) {
            Ok(text) => Ok(Some(Value::string(text))),
            Err(error) => Err(Fault::NotText(culprit(bytes_of(&error.into_bytes())))),
        }
    }

    fn chunk(&mut self, reach: &Reach) -> Result<Option<Value>, Fault> {
        let mut bytes = vec![0; BUFFER];
        let mut filled = 0;
        while filled < BUFFER {
            match self.opened(reach)?.read(&mut bytes[filled..]) {
                Ok(0) => break,
                Ok(read) => filled += read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(self.cannot(error)),
            }
        }
        Ok((filled > 0).then(|| bytes_of(&bytes[..filled])))
    }
}

fn bytes_of(bytes: &[u8]) -> Value {
    Value::vector(Vector::of_bytes(&Item::Number(Element::Uint8), bytes))
}
