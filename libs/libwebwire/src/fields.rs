//! The parts of a message: numbers, text, bytes and lists.
use alloc::{string::String, vec::Vec};

/// The content does not match its kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Broken;

pub(crate) struct Reader<'a>(pub &'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, length: usize) -> Result<&'a [u8], Broken> {
        let (part, rest) = self.0.split_at_checked(length).ok_or(Broken)?;
        self.0 = rest;
        Ok(part)
    }
}

pub(crate) trait Field: Sized {
    fn write(&self, out: &mut Vec<u8>);
    fn read(from: &mut Reader) -> Result<Self, Broken>;
}

macro_rules! numbers {
    ($($kind:ty)*) => {$(
        impl Field for $kind {
            fn write(&self, out: &mut Vec<u8>) {
                out.extend(self.to_le_bytes());
            }
            fn read(from: &mut Reader) -> Result<Self, Broken> {
                let part = from.take(size_of::<$kind>())?;
                Ok(<$kind>::from_le_bytes(part.try_into().map_err(|_| Broken)?))
            }
        }
    )*};
}
numbers!(u32 i32);

impl Field for bool {
    fn write(&self, out: &mut Vec<u8>) {
        u32::from(*self).write(out);
    }
    fn read(from: &mut Reader) -> Result<Self, Broken> {
        match u32::read(from)? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(Broken),
        }
    }
}

impl Field for String {
    fn write(&self, out: &mut Vec<u8>) {
        (self.len() as u32).write(out);
        out.extend(self.as_bytes());
    }
    fn read(from: &mut Reader) -> Result<Self, Broken> {
        let length = u32::read(from)? as usize;
        let text = core::str::from_utf8(from.take(length)?).map_err(|_| Broken)?;
        Ok(text.into())
    }
}

impl Field for (String, String) {
    fn write(&self, out: &mut Vec<u8>) {
        self.0.write(out);
        self.1.write(out);
    }

    fn read(from: &mut Reader) -> Result<Self, Broken> {
        Ok((String::read(from)?, String::read(from)?))
    }
}

impl<T: Field> Field for Vec<T> {
    fn write(&self, out: &mut Vec<u8>) {
        (self.len() as u32).write(out);
        self.iter().for_each(|one| one.write(out));
    }
    fn read(from: &mut Reader) -> Result<Self, Broken> {
        let count = u32::read(from)? as usize;
        // Every entry takes space, so a wrong count cannot ask for memory.
        if count > from.0.len() / 4 {
            return Err(Broken);
        }
        (0..count).map(|_| T::read(from)).collect()
    }
}
