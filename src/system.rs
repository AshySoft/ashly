#[cfg(unix)]
mod units {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    use crate::vector::Element;

    pub(crate) type Unit = u8;

    pub(crate) const ELEMENT: Element = Element::Uint8;

    pub(crate) fn units(name: &OsStr) -> Vec<Unit> {
        name.as_bytes().to_vec()
    }

    pub(crate) fn text(units: &[Unit]) -> Option<String> {
        str::from_utf8(units).ok().map(str::to_owned)
    }

    pub(crate) fn written(units: &[Unit]) -> Vec<Unit> {
        units.to_vec()
    }
}

#[cfg(windows)]
mod units {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    use crate::vector::Element;

    pub(crate) type Unit = u16;

    pub(crate) const ELEMENT: Element = Element::Uint16;

    const SLASH: Unit = 0x2F;
    const BACKSLASH: Unit = 0x5C;
    const COLON: Unit = 0x3A;
    const VERBATIM: [Unit; 4] = [BACKSLASH, BACKSLASH, 0x3F, BACKSLASH];

    pub(crate) fn units(name: &OsStr) -> Vec<Unit> {
        name.encode_wide().collect()
    }

    pub(crate) fn text(units: &[Unit]) -> Option<String> {
        String::from_utf16(units).ok()
    }

    pub(crate) fn written(units: &[Unit]) -> Vec<Unit> {
        let start = match units.strip_prefix(&VERBATIM) {
            Some(rest) if drive(rest) => VERBATIM.len(),
            _ => 0,
        };
        units[start..].iter().map(|&unit| if unit == BACKSLASH { SLASH } else { unit }).collect()
    }

    fn drive(units: &[Unit]) -> bool {
        let letter = |unit: &Unit| u8::try_from(*unit).is_ok_and(|letter| letter.is_ascii_alphabetic());
        matches!(units, [first, COLON, ..] if letter(first))
    }
}

pub(crate) use units::{ELEMENT, Unit, text, units, written};
