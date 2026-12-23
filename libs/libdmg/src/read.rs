//! Checked access to image bytes.
use alloc::{boxed::Box, vec, vec::Vec};
use core::fmt;

pub type Result<T> = core::result::Result<T, Error>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The underlying file could not be read.
    Io,
    Truncated,
    Damaged(&'static str),
    Unsupported(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io => f.write_str("the file could not be read"),
            Error::Truncated => f.write_str("the image is incomplete"),
            Error::Damaged(what) => write!(f, "the image is damaged: {what}"),
            Error::Unsupported(what) => write!(f, "not supported: {what}"),
        }
    }
}

/// Random access to bytes: a file, an unpacked image or a partition.
pub trait Source {
    fn len(&self) -> u64;
    /// Fills `buf` completely or fails.
    fn read_at(&self, at: u64, buf: &mut [u8]) -> Result<()>;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl Source for Vec<u8> {
    fn len(&self) -> u64 {
        self.as_slice().len() as u64
    }
    fn read_at(&self, at: u64, buf: &mut [u8]) -> Result<()> {
        let at = usize::try_from(at).map_err(|_| Error::Truncated)?;
        buf.copy_from_slice(bytes(self, at, buf.len())?);
        Ok(())
    }
}

/// A partition of another source.
pub struct Part {
    pub source: Box<dyn Source>,
    pub start: u64,
    pub len: u64,
}

impl Source for Part {
    fn len(&self) -> u64 {
        self.len
    }
    fn read_at(&self, at: u64, buf: &mut [u8]) -> Result<()> {
        if at.checked_add(buf.len() as u64).is_none_or(|end| end > self.len) {
            return Err(Error::Truncated);
        }
        self.source.read_at(self.start.checked_add(at).ok_or(Error::Truncated)?, buf)
    }
}

/// Reads a table whose size comes from the image. `limit` bounds the memory.
pub fn load(source: &dyn Source, at: u64, len: u64, limit: u64) -> Result<Vec<u8>> {
    if len > limit {
        return Err(Error::Damaged("table too large"));
    }
    if at.checked_add(len).is_none_or(|end| end > source.len()) {
        return Err(Error::Truncated);
    }
    let mut data = vec![0; len as usize];
    source.read_at(at, &mut data)?;
    Ok(data)
}

pub fn bytes(data: &[u8], at: usize, len: usize) -> Result<&[u8]> {
    data.get(at..at.checked_add(len).ok_or(Error::Truncated)?).ok_or(Error::Truncated)
}

macro_rules! reader {
    ($($name:ident $ty:ty, $conv:ident;)*) => {$(
        pub fn $name(data: &[u8], at: usize) -> Result<$ty> {
            let raw = bytes(data, at, core::mem::size_of::<$ty>())?;
            Ok(<$ty>::$conv(raw.try_into().map_err(|_| Error::Truncated)?))
        }
    )*};
}
reader! {
    le16 u16, from_le_bytes; le32 u32, from_le_bytes; le64 u64, from_le_bytes;
    be16 u16, from_be_bytes; be32 u32, from_be_bytes; be64 u64, from_be_bytes;
}
