use std::io::Write as _;
use std::mem;
use std::ops::Deref;

use flate2::Compression;
use flate2::write::{DeflateEncoder, GzEncoder, ZlibEncoder};
use miniz_oxide::inflate::TINFLStatus;
use miniz_oxide::inflate::core::{DecompressorOxide, decompress, inflate_flags};
use ruzstd::decoding::FrameDecoder;
use ruzstd::encoding::{CompressionLevel, compress_to_vec};

use crate::builtins::equal;
use crate::error::Fault;
use crate::gathered::Next;
use crate::numbers::whole;
use crate::printer::culprit;
use crate::stepping::items;
use crate::value::Value;
use crate::vector::{Element, Item, Vector};
use crate::writing::data_of;

const PIECE: usize = 65_536;
const WINDOW: usize = 32_768;
const ZSTD: u32 = 0xfd2f_b528;
const WRITTEN: &str = "a vector takes every write";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Format {
    Gzip,
    Zlib,
    Deflate,
    Zstd,
}

pub(crate) enum Encoder {
    Gzip(GzEncoder<Vec<u8>>),
    Zlib(ZlibEncoder<Vec<u8>>),
    Deflate(DeflateEncoder<Vec<u8>>),
    Zstd(Vec<u8>),
}

enum Phase {
    Start,
    Header(u8),
    Inflate(Box<Inflater>),
    Trailer,
    Zstd(Box<FrameDecoder>, bool),
    Skip(usize),
    Done,
}

#[derive(Default)]
struct Input {
    bytes: Vec<u8>,
    passed: usize,
}

pub(crate) struct Decoder {
    format: Format,
    input: Input,
    output: Vec<u8>,
    ended: bool,
    phase: Phase,
    members: usize,
    crc: crc32fast::Hasher,
    size: u32,
    expected: Option<u64>,
    produced: u64,
}

impl Format {
    pub(crate) fn of(name: &Value) -> Self {
        match name {
            Value::Keyword(keyword) if keyword.name() == "gzip" => Self::Gzip,
            Value::Keyword(keyword) if keyword.name() == "zlib" => Self::Zlib,
            Value::Keyword(keyword) if keyword.name() == "deflate" => Self::Deflate,
            _ => Self::Zstd,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Gzip => "gzip",
            Self::Zlib => "zlib",
            Self::Deflate => "deflate",
            Self::Zstd => "zstd",
        }
    }
}

fn bytes(bytes: &[u8]) -> Value {
    Value::vector(Vector::of_bytes(&Item::Number(Element::Uint8), bytes))
}

pub(crate) fn joined(chunks: &Value) -> Result<Value, Fault> {
    let mut all = Vec::new();
    for chunk in items(chunks) {
        for piece in data_of(chunk?)?.pieces() {
            all.extend_from_slice(piece);
        }
    }
    Ok(bytes(&all))
}

impl Encoder {
    pub(crate) fn new(format: &Value, level: &Value) -> Result<Self, Fault> {
        let format = Format::of(format);
        let level = match u32::try_from(whole(level)?) {
            Ok(level) if level <= 9 => Compression::new(level),
            _ => return Err(Fault::NotALevel(culprit(level))),
        };
        Ok(match format {
            Format::Gzip => Self::Gzip(GzEncoder::new(Vec::new(), level)),
            Format::Zlib => Self::Zlib(ZlibEncoder::new(Vec::new(), level)),
            Format::Deflate => Self::Deflate(DeflateEncoder::new(Vec::new(), level)),
            Format::Zstd => Self::Zstd(Vec::new()),
        })
    }

    pub(crate) fn feed(&mut self, chunk: &Value) -> Result<(), Fault> {
        for piece in data_of(chunk)?.pieces() {
            match self {
                Self::Gzip(encoder) => encoder.write_all(piece).expect(WRITTEN),
                Self::Zlib(encoder) => encoder.write_all(piece).expect(WRITTEN),
                Self::Deflate(encoder) => encoder.write_all(piece).expect(WRITTEN),
                Self::Zstd(held) => held.extend_from_slice(piece),
            }
        }
        Ok(())
    }

    pub(crate) fn end(&mut self) -> Value {
        let written = match mem::replace(self, Self::Zstd(Vec::new())) {
            Self::Gzip(encoder) => encoder.finish().expect(WRITTEN),
            Self::Zlib(encoder) => encoder.finish().expect(WRITTEN),
            Self::Deflate(encoder) => encoder.finish().expect(WRITTEN),
            Self::Zstd(held) => compress_to_vec(&held[..], CompressionLevel::Fastest),
        };
        bytes(&written)
    }
}

pub(crate) struct Inflater {
    core: DecompressorOxide,
    window: Box<[u8]>,
    at: usize,
    flags: u32,
}

impl Inflater {
    fn new(zlib: bool) -> Box<Self> {
        let wrapped = if zlib {
            inflate_flags::TINFL_FLAG_PARSE_ZLIB_HEADER | inflate_flags::TINFL_FLAG_COMPUTE_ADLER32
        } else {
            inflate_flags::TINFL_FLAG_IGNORE_ADLER32
        };
        let flags = wrapped
            | inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF
            | inflate_flags::TINFL_FLAG_HAS_MORE_INPUT;
        Box::new(Self { core: DecompressorOxide::new(), window: vec![0; WINDOW + PIECE].into(), at: 0, flags })
    }

    fn run(&mut self, input: &[u8]) -> (TINFLStatus, usize, &[u8]) {
        if self.at == self.window.len() {
            self.window.copy_within(self.at - WINDOW..self.at, 0);
            self.at = WINDOW;
        }
        let (status, consumed, written) = decompress(&mut self.core, input, &mut self.window, self.at, self.flags);
        let start = self.at;
        self.at += written;
        (status, consumed, &self.window[start..self.at])
    }
}

impl Deref for Input {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.bytes[self.passed..]
    }
}

impl Input {
    fn pass(&mut self, count: usize) {
        self.passed += count;
    }

    fn add(&mut self, piece: &[u8]) {
        self.bytes.drain(..mem::take(&mut self.passed));
        self.bytes.extend_from_slice(piece);
    }
}

impl Decoder {
    pub(crate) fn new(format: &Value) -> Self {
        Self {
            format: Format::of(format),
            input: Input::default(),
            output: Vec::new(),
            ended: false,
            phase: Phase::Start,
            members: 0,
            crc: crc32fast::Hasher::new(),
            size: 0,
            expected: None,
            produced: 0,
        }
    }

    fn bad(&self) -> Fault {
        Fault::NotCompressed(self.format.name())
    }

    pub(crate) fn feed(&mut self, chunk: &Value, end: &Value) -> Result<(), Fault> {
        if equal(chunk, end)? {
            self.ended = true;
            return Ok(());
        }
        for piece in data_of(chunk)?.pieces() {
            self.input.add(piece);
        }
        Ok(())
    }

    pub(crate) fn next(&mut self) -> Result<Next, Fault> {
        while self.output.len() < PIECE {
            if !self.step()? {
                break;
            }
        }
        if !self.output.is_empty() {
            let taken = self.output.len().min(PIECE);
            let piece = bytes(&self.output[..taken]);
            self.output.drain(..taken);
            return Ok(Next::Value(piece));
        }
        if !self.ended {
            return Ok(Next::Need);
        }
        let finished = match self.phase {
            Phase::Start => self.members > 0 && self.input.is_empty(),
            Phase::Done => self.input.is_empty(),
            _ => false,
        };
        if finished { Ok(Next::End) } else { Err(self.bad()) }
    }

    fn step(&mut self) -> Result<bool, Fault> {
        match &mut self.phase {
            Phase::Start => self.start(),
            Phase::Header(_) => Ok(self.header()),
            Phase::Inflate(_) => self.inflate(),
            Phase::Trailer => self.trailer(),
            Phase::Zstd(..) => self.zstd(),
            Phase::Skip(left) => {
                let skipped = (*left).min(self.input.len());
                *left -= skipped;
                self.input.pass(skipped);
                if *left == 0 {
                    self.phase = Phase::Start;
                }
                Ok(skipped > 0 || matches!(self.phase, Phase::Start))
            }
            Phase::Done => {
                if self.input.is_empty() {
                    Ok(false)
                } else {
                    Err(self.bad())
                }
            }
        }
    }

    fn start(&mut self) -> Result<bool, Fault> {
        if self.input.is_empty() {
            return Ok(false);
        }
        match self.format {
            Format::Deflate => self.phase = Phase::Inflate(Inflater::new(false)),
            Format::Zlib => self.phase = Phase::Inflate(Inflater::new(true)),
            Format::Gzip => {
                let input = &self.input;
                if (input.len() >= 2 && input[..2] != [0x1f, 0x8b])
                    || (input.len() >= 4 && (input[2] != 8 || input[3] & 0xe0 != 0))
                {
                    return Err(self.bad());
                }
                if input.len() < 10 {
                    return Ok(false);
                }
                self.phase = Phase::Header(input[3]);
                self.input.pass(10);
                (self.crc, self.size) = (crc32fast::Hasher::new(), 0);
            }
            Format::Zstd => return self.frame(),
        }
        Ok(true)
    }

    fn header(&mut self) -> bool {
        let Phase::Header(flags) = &mut self.phase else { unreachable!("reading a header") };
        let Some(field) = [4, 8, 16, 2].into_iter().find(|field| *flags & field != 0) else {
            self.phase = Phase::Inflate(Inflater::new(false));
            return true;
        };
        let length = match field {
            4 => 2 + self.input.first_chunk().map_or(0, |&length| usize::from(u16::from_le_bytes(length))),
            2 => 2,
            _ => {
                let Some(zero) = self.input.iter().position(|&byte| byte == 0) else {
                    self.input.pass(self.input.len());
                    return false;
                };
                zero + 1
            }
        };
        let whole = length <= self.input.len();
        if whole {
            *flags &= !field;
            self.input.pass(length);
        }
        whole
    }

    fn inflate(&mut self) -> Result<bool, Fault> {
        let Phase::Inflate(inflater) = &mut self.phase else { unreachable!("inflating") };
        let (status, consumed, written) = inflater.run(&self.input);
        self.input.pass(consumed);
        if self.format == Format::Gzip {
            self.crc.update(written);
            self.size = self.size.wrapping_add(u32::try_from(written.len()).expect("a piece fits 32 bits"));
        }
        self.output.extend_from_slice(written);
        let moved = consumed > 0 || !written.is_empty();
        match status {
            TINFLStatus::Done => {
                self.members += 1;
                self.phase = if self.format == Format::Gzip { Phase::Trailer } else { Phase::Done };
                Ok(true)
            }
            TINFLStatus::NeedsMoreInput | TINFLStatus::HasMoreOutput => Ok(moved),
            _ => Err(self.bad()),
        }
    }

    fn trailer(&mut self) -> Result<bool, Fault> {
        if self.input.len() < 8 {
            return Ok(false);
        }
        let crc = u32::from_le_bytes(self.input[..4].try_into().expect("four bytes"));
        let size = u32::from_le_bytes(self.input[4..8].try_into().expect("four bytes"));
        if crc != mem::take(&mut self.crc).finalize() || size != self.size {
            return Err(self.bad());
        }
        self.input.pass(8);
        self.phase = Phase::Start;
        Ok(true)
    }

    fn frame(&mut self) -> Result<bool, Fault> {
        if self.input.len() < 8 && !self.ended {
            return Ok(false);
        }
        let magic = self.input.get(..4).map(|magic| u32::from_le_bytes(magic.try_into().expect("four bytes")));
        if magic.is_some_and(|magic| magic & 0xffff_fff0 == 0x184d_2a50) {
            let length = self.input.get(4..8).ok_or_else(|| self.bad())?;
            let length = u32::from_le_bytes(length.try_into().expect("four bytes"));
            self.input.pass(8);
            self.phase = Phase::Skip(usize::try_from(length).expect("a length fits"));
            return Ok(true);
        }
        if magic != Some(ZSTD) {
            return Err(self.bad());
        }
        let Some(&descriptor) = self.input.get(4) else { return Err(self.bad()) };
        let single = descriptor & 0x20 != 0;
        let window = usize::from(!single);
        let dictionary = [0, 1, 2, 4][usize::from(descriptor & 3)];
        let content = [usize::from(single), 2, 4, 8][usize::from(descriptor >> 6)];
        let length = 5 + window + dictionary + content;
        if self.input.len() < length {
            return if self.ended { Err(self.bad()) } else { Ok(false) };
        }
        let mut decoder = Box::new(FrameDecoder::new());
        let mut header = &self.input[..length];
        if decoder.init(&mut header).is_err() {
            return Err(self.bad());
        }
        self.input.pass(length);
        (self.expected, self.produced) = ((content > 0).then(|| decoder.content_size()), 0);
        self.phase = Phase::Zstd(decoder, descriptor & 4 != 0);
        Ok(true)
    }

    fn zstd(&mut self) -> Result<bool, Fault> {
        let Phase::Zstd(decoder, checksum) = &mut self.phase else { unreachable!("decoding a frame") };
        let whole = block(&self.input)?.map(|(length, last)| length + if last && *checksum { 4 } else { 0 });
        let source = match whole {
            _ if decoder.is_finished() || decoder.can_collect() >= PIECE => &self.input[..0],
            Some(length) if length <= self.input.len() => &self.input[..length],
            _ if decoder.can_collect() > 0 => &self.input[..0],
            _ => return Ok(false),
        };
        let mut out = vec![0; PIECE];
        let (read, written) = decoder.decode_from_to(source, &mut out).map_err(|_| Fault::NotCompressed("zstd"))?;
        if read > self.input.len() {
            return Err(Fault::NotCompressed("zstd"));
        }
        self.input.pass(read);
        self.output.extend_from_slice(&out[..written]);
        self.produced += written as u64;
        if decoder.is_finished() && decoder.can_collect() == 0 && written == 0 {
            let checksum = decoder.get_checksum_from_data();
            if (checksum.is_some() && checksum != decoder.get_calculated_checksum())
                || self.expected.is_some_and(|expected| expected != self.produced)
            {
                return Err(Fault::NotCompressed("zstd"));
            }
            self.members += 1;
            self.phase = Phase::Start;
            return Ok(true);
        }
        Ok(read > 0 || written > 0)
    }
}

fn block(input: &[u8]) -> Result<Option<(usize, bool)>, Fault> {
    let Some(&[low, middle, high]) = input.get(..3) else { return Ok(None) };
    let header = u32::from_le_bytes([low, middle, high, 0]);
    let size = usize::try_from(header >> 3).expect("a block's size fits");
    let content = match (header >> 1) & 3 {
        0 | 2 => size,
        1 => 1,
        _ => return Err(Fault::NotCompressed("zstd")),
    };
    Ok(Some((3 + content, header & 1 == 1)))
}

#[cfg(test)]
mod tests {
    use super::{Decoder, Next, bytes};
    use crate::value::{Symbols, Value};

    #[test]
    fn a_zstd_frame_is_decoded_a_block_at_a_time_as_its_pieces_are_asked_for() {
        let mut frame = vec![0x28, 0xb5, 0x2f, 0xfd, 0, 7 << 3];
        for at in 0..9_000 {
            let header = u32::from(at == 8_999) | 1 << 1 | (128 * 1024) << 3;
            frame.extend_from_slice(&header.to_le_bytes()[..3]);
            frame.push(b'A');
        }
        let mut decoder = Decoder::new(&Value::Empty);
        decoder.feed(&bytes(&frame), &Value::Empty).expect("bytes are fed");
        assert!(matches!(decoder.next(), Ok(Next::Value(_))));
        assert!(decoder.input.len() > 35_000, "{}", decoder.input.len());
    }

    #[test]
    fn a_gzip_headers_fields_are_passed_as_they_arrive() {
        let mut decoder = Decoder::new(&Value::Keyword(Symbols::default().keyword("gzip")));
        let fields = b"\x1f\x8b\x08\x1e\0\0\0\0\0\xff\x04\0more the name\0the comment\0hc";
        for &byte in fields {
            decoder.feed(&bytes(&[byte]), &Value::Empty).expect("bytes are fed");
            assert!(matches!(decoder.next(), Ok(Next::Need)));
            assert!(decoder.input.len() < 10, "{}", decoder.input.len());
        }
        assert_eq!(decoder.input.len(), 0);
        let data = b"\x4b\xcd\x49\x53\xc8\xce\xcc\x4b\x07\0\x1b\xa6\xda\x2d\x08\0\0\0";
        decoder.feed(&bytes(data), &Value::Empty).expect("bytes are fed");
        let Ok(Next::Value(told)) = decoder.next() else { panic!("the data follows its header") };
        assert_eq!(told.to_string(), bytes(b"elf king").to_string());
    }
}
