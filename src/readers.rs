use std::io;

use crate::buffer::{Buffer, unended};
use crate::calls::{self, File};
use crate::compression;
use crate::csv;
use crate::encodings::{text, vector};
use crate::error::Fault;
use crate::gathered::Next;
use crate::grants::{Access, Follow, Reach};
use crate::hashes;
use crate::http;
use crate::json;
use crate::layout::{Filename, Maybe};
use crate::net::{self, Handle};
use crate::outside::{path_of, shown};
use crate::printer::culprit;
use crate::value::{Symbol, Value};
use crate::yaml;

const BUFFER: usize = 65_536;

#[derive(Clone, Copy)]
#[repr(u8)]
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

#[repr(u8)]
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

#[repr(C)]
pub(crate) struct FileReader {
    path: Filename,
    file: Maybe<File>,
    kept: Buffer,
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
            let named = Filename::from(path_of(path)?.into_owned());
            let file = FileReader { path: named, file: Maybe::Nothing, kept: Buffer::new() };
            Ok(Handle::reader(&culprit(path).to_string(), Reader::File(Box::new(file))))
        }
        (Reading::FileLine, [reader, end]) => item(reader, end, |file| file.line(reach)),
        (Reading::FileChunk, [reader, end]) => item(reader, end, |file| file.chunk(reach)),
        (Reading::LineReader, []) => Ok(Handle::reader("lines", Reader::Lines(Box::default()))),
        (Reading::JsonParse, [text]) => json::parse(text),
        (Reading::JsonString, [value, indent]) => json::string(value, indent),
        (Reading::JsonReader, [at]) => Ok(Handle::reader("json", Reader::Json(Box::new(json::Stream::new(at)?)))),
        (Reading::CsvParse, [text, header]) => csv::parse(text, header),
        (Reading::CsvString, [rows]) => csv::string(rows),
        (Reading::CsvReader, [header]) => Ok(Handle::reader("csv", Reader::Csv(Box::new(csv::Stream::new(header)?)))),
        (Reading::YamlReader, []) => Ok(Handle::reader("yaml", Reader::Yaml(Box::new(yaml::Stream::new())))),
        (Reading::HashStart, [name]) => {
            let state = hashes::of(name)?;
            Ok(Handle::reader(&culprit(name).to_string(), Reader::Hash(Box::new(state))))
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
            &culprit(format).to_string(),
            Reader::Decoder(Box::new(compression::Decoder::new(format))),
        )),
        (Reading::Encoder, [format, level]) => {
            let encoder = compression::Encoder::new(format, level)?;
            Ok(Handle::reader(&culprit(format).to_string(), Reader::Encoder(Box::new(encoder))))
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
    fn read<T>(
        &mut self,
        reach: &Reach,
        take: impl FnOnce(&mut Buffer, &mut dyn FnMut(&mut [u8]) -> io::Result<usize>) -> io::Result<T>,
    ) -> Result<T, Fault> {
        let cannot = |error| Fault::CannotRead(shown(&self.path), error);
        if self.file.get().is_none() {
            let path = reach.path(&self.path, Access::Read, Follow::Links).map_err(cannot)?;
            self.file = Maybe::Just(calls::open_file(&path).map_err(cannot)?);
        }
        let file = self.file.get().expect("a file was opened");
        take(&mut self.kept, &mut |room| file.read(room)).map_err(|error| {
            self.kept.pass(self.kept.len());
            cannot(error)
        })
    }

    fn line(&mut self, reach: &Reach) -> Result<Option<Value>, Fault> {
        let line = self.read(reach, |kept, read| kept.read_line(BUFFER, read))?;
        if line.is_empty() { Ok(None) } else { text(unended(line)).map(Some) }
    }

    fn chunk(&mut self, reach: &Reach) -> Result<Option<Value>, Fault> {
        let count = self.read(reach, |kept, read| {
            while kept.len() < BUFFER && kept.fill(BUFFER - kept.len(), &mut *read)? > 0 {}
            Ok(kept.len().min(BUFFER))
        })?;
        let chunk = (count > 0).then(|| vector(&self.kept[..count]));
        self.kept.pass(count);
        Ok(chunk)
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::path::Path;
    use std::{fs, thread};

    use super::{Buffer, FileReader, Filename, Maybe, Reach, calls};

    #[test]
    fn the_part_of_a_line_read_before_a_read_fails_is_lost_as_rusts_reader_loses_it() {
        let path = Path::new("target/tests/readers/cut");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "short\nnext\n").unwrap();
        let file = Maybe::Just(calls::open_file(path).unwrap());
        let mut reader = FileReader { path: Filename::from(path.to_owned()), file, kept: Buffer::new() };
        reader.kept.add(b"cut ");
        let mut reader = thread::spawn(move || {
            calls::refuse(libc::SYS_read, libc::EIO);
            assert!(reader.line(&Reach::new()).is_err());
            reader
        })
        .join()
        .unwrap();
        let line = reader.line(&Reach::new()).unwrap().unwrap();
        assert_eq!(line.as_text().as_deref(), Some("short"));
    }
}
