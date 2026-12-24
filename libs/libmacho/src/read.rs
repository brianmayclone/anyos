//! Checked access to file bytes.
use core::fmt;

pub type Result<T> = core::result::Result<T, Error>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    NotMachO,
    Truncated,
    Range,
    /// A load command or table contradicts itself.
    Malformed(&'static str),
    Unsupported(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotMachO => f.write_str("not a 64-bit Mach-O file"),
            Error::Truncated => f.write_str("file is truncated"),
            Error::Range => f.write_str("address or size out of range"),
            Error::Malformed(what) => write!(f, "damaged file: {what}"),
            Error::Unsupported(what) => write!(f, "not supported: {what}"),
        }
    }
}

pub fn bytes(data: &[u8], at: usize, len: usize) -> Result<&[u8]> {
    let end = at.checked_add(len).ok_or(Error::Range)?;
    data.get(at..end).ok_or(Error::Truncated)
}

macro_rules! reader {
    ($name:ident, $ty:ty, $conv:ident) => {
        pub fn $name(data: &[u8], at: usize) -> Result<$ty> {
            let raw = bytes(data, at, core::mem::size_of::<$ty>())?;
            Ok(<$ty>::$conv(raw.try_into().map_err(|_| Error::Truncated)?))
        }
    };
}
reader!(le16, u16, from_le_bytes);
reader!(le32, u32, from_le_bytes);
reader!(le64, u64, from_le_bytes);
reader!(be32, u32, from_be_bytes);
reader!(be64, u64, from_be_bytes);

/// NUL-terminated string starting at `at`.
pub fn cstr(data: &[u8], at: usize) -> Result<&str> {
    core::str::from_utf8(until_nul(data, at)?).map_err(|_| Error::Malformed("name is not UTF-8"))
}

/// The bytes from `at` up to a NUL.
pub fn until_nul(data: &[u8], at: usize) -> Result<&[u8]> {
    let tail = data.get(at..).ok_or(Error::Truncated)?;
    let len = tail.iter().position(|&b| b == 0).ok_or(Error::Malformed("unterminated string"))?;
    Ok(&tail[..len])
}

/// Fixed-size, NUL-padded name.
pub fn name16(data: &[u8], at: usize) -> Result<&str> {
    let raw = bytes(data, at, 16)?;
    let len = raw.iter().position(|&b| b == 0).unwrap_or(16);
    core::str::from_utf8(&raw[..len]).map_err(|_| Error::Malformed("name is not UTF-8"))
}

pub fn uleb(data: &[u8], at: &mut usize) -> Result<u64> {
    let (mut value, mut shift) = (0u64, 0u32);
    loop {
        let byte = *data.get(*at).ok_or(Error::Truncated)?;
        *at += 1;
        let part = (byte & 0x7f) as u64;
        if shift > 63 || (shift == 63 && part > 1) {
            return Err(Error::Malformed("number too long"));
        }
        value |= part << shift;
        if byte & 0x80 == 0 {
            return Ok(value);
        }
        shift += 7;
    }
}

pub fn sleb(data: &[u8], at: &mut usize) -> Result<i64> {
    let (mut value, mut shift) = (0i64, 0u32);
    loop {
        let byte = *data.get(*at).ok_or(Error::Truncated)?;
        *at += 1;
        if shift > 63 {
            return Err(Error::Malformed("number too long"));
        }
        value |= ((byte & 0x7f) as i64) << shift;
        shift += 7;
        if byte & 0x80 == 0 {
            if shift < 64 && byte & 0x40 != 0 {
                value |= -1i64 << shift;
            }
            return Ok(value);
        }
    }
}
