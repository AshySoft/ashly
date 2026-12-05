use std::fs::File;
use std::io::{self, IoSlice, Write as _};

use crate::error::Fault;
use crate::printer::culprit;
use crate::value::Value;
use crate::vector::Element;

pub(crate) fn pieces(data: &Value) -> Result<Vec<&[u8]>, Fault> {
    match data {
        Value::String(text) => Ok(vec![text.as_bytes()]),
        Value::Vector(vector) if vector.element() == Some(Element::Uint8) => Ok(vector.chunks().collect()),
        _ => Err(Fault::NotA(culprit(":string or (vector :uint8)"), culprit(data))),
    }
}

pub(crate) fn written(mut file: &File, pieces: &[&[u8]]) -> io::Result<()> {
    let mut slices: Vec<IoSlice> =
        pieces.iter().filter(|piece| !piece.is_empty()).map(|piece| IoSlice::new(piece)).collect();
    let mut left = &mut slices[..];
    while !left.is_empty() {
        match file.write_vectored(left) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(wrote) => IoSlice::advance_slices(&mut left, wrote),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}
