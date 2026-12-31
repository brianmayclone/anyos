//! Character sets that spreadsheets write CSV files in.
use alloc::borrow::Cow;
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Charset {
    Utf8,
    /// With the mark at the start that Excel needs to recognise UTF-8.
    Utf8Mark,
    Utf16Le,
    Utf16Be,
    Windows1252,
}

pub struct Decoded<'a> {
    pub text: Cow<'a, str>,
    pub charset: Charset,
    /// Letters that were damaged and are now U+FFFD.
    pub replaced: usize,
}

pub struct Encoded {
    pub bytes: Vec<u8>,
    /// Letters that the character set does not have and that are now `?`.
    pub replaced: usize,
}

/// 0x80 to 0x9F of Windows-1252. The five unused places keep their number, as WHATWG says.
const HIGH: [u16; 32] = [
    0x20AC, 0x0081, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160,
    0x2039, 0x0152, 0x008D, 0x017D, 0x008F, 0x0090, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022,
    0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x009D, 0x017E, 0x0178,
];

/// Reads bytes as text. `None` finds the character set.
pub fn decode(bytes: &[u8], charset: Option<Charset>) -> Decoded<'_> {
    let charset = charset.unwrap_or_else(|| detect(bytes));
    match charset {
        Charset::Utf8 | Charset::Utf8Mark => {
            let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
            match core::str::from_utf8(bytes) {
                Ok(text) => Decoded { text: Cow::Borrowed(text), charset, replaced: 0 },
                Err(_) => {
                    let before = count_marks(bytes);
                    let text = String::from_utf8_lossy(bytes);
                    let after = text.matches('\u{FFFD}').count();
                    Decoded { text, charset, replaced: after.saturating_sub(before) }
                }
            }
        }
        Charset::Utf16Le => utf16(bytes, charset, u16::from_le_bytes),
        Charset::Utf16Be => utf16(bytes, charset, u16::from_be_bytes),
        Charset::Windows1252 => {
            let text = bytes.iter().map(|&byte| from_1252(byte)).collect::<String>();
            Decoded { text: Cow::Owned(text), charset, replaced: 0 }
        }
    }
}

/// Writes text in a character set, with its mark at the start where one is usual.
pub fn encode(text: &str, charset: Charset) -> Encoded {
    let mut bytes = Vec::with_capacity(text.len() + 3);
    let mut replaced = 0;
    match charset {
        Charset::Utf8 => bytes.extend_from_slice(text.as_bytes()),
        Charset::Utf8Mark => {
            bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
            bytes.extend_from_slice(text.as_bytes());
        }
        Charset::Utf16Le => {
            bytes.extend_from_slice(&[0xFF, 0xFE]);
            text.encode_utf16().for_each(|unit| bytes.extend_from_slice(&unit.to_le_bytes()));
        }
        Charset::Utf16Be => {
            bytes.extend_from_slice(&[0xFE, 0xFF]);
            text.encode_utf16().for_each(|unit| bytes.extend_from_slice(&unit.to_be_bytes()));
        }
        Charset::Windows1252 => {
            for letter in text.chars() {
                bytes.push(to_1252(letter).unwrap_or_else(|| {
                    replaced += 1;
                    b'?'
                }));
            }
        }
    }
    Encoded { bytes, replaced }
}

fn detect(bytes: &[u8]) -> Charset {
    match bytes {
        [0xEF, 0xBB, 0xBF, ..] => return Charset::Utf8Mark,
        [0xFF, 0xFE, ..] => return Charset::Utf16Le,
        [0xFE, 0xFF, ..] => return Charset::Utf16Be,
        _ => {}
    }
    // Separators and digits of UTF-16 have one byte that is zero, always on the same side.
    let sample = &bytes[..bytes.len().min(4096) & !1];
    let pairs = sample.len() / 2;
    let zeros = |side: usize| sample.iter().skip(side).step_by(2).filter(|&&b| b == 0).count();
    if pairs > 0 {
        let (even, odd) = (zeros(0), zeros(1));
        if odd * 2 > pairs && even * 10 < pairs {
            return Charset::Utf16Le;
        }
        if even * 2 > pairs && odd * 10 < pairs {
            return Charset::Utf16Be;
        }
    }
    match core::str::from_utf8(bytes) {
        Ok(_) => Charset::Utf8,
        Err(_) => Charset::Windows1252,
    }
}

fn utf16(bytes: &[u8], charset: Charset, join: fn([u8; 2]) -> u16) -> Decoded<'static> {
    let pairs = bytes.chunks_exact(2);
    let mut replaced = pairs.remainder().len();
    let units = pairs.map(|pair| join([pair[0], pair[1]]));
    let mut text = String::with_capacity(bytes.len() / 2);
    for letter in char::decode_utf16(units) {
        text.push(letter.unwrap_or_else(|_| {
            replaced += 1;
            char::REPLACEMENT_CHARACTER
        }));
    }
    if text.starts_with('\u{FEFF}') {
        text.remove(0);
    }
    Decoded { text: Cow::Owned(text), charset, replaced }
}

fn count_marks(bytes: &[u8]) -> usize {
    bytes.windows(3).filter(|part| *part == [0xEF, 0xBF, 0xBD]).count()
}

fn from_1252(byte: u8) -> char {
    match byte {
        0x80..=0x9F => char::from_u32(HIGH[usize::from(byte - 0x80)].into()).unwrap_or('?'),
        _ => char::from(byte),
    }
}

fn to_1252(letter: char) -> Option<u8> {
    let code = u32::from(letter);
    if code < 0x80 || (0xA0..=0xFF).contains(&code) {
        return u8::try_from(code).ok();
    }
    let place = HIGH.iter().position(|&high| u32::from(high) == code)?;
    u8::try_from(place + 0x80).ok()
}
