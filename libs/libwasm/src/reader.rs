// SPDX-License-Identifier: MIT
//! Reads the numbers and names of the binary format.

use crate::{Error, ValType};
use alloc::string::String;

pub(crate) type Result<T> = core::result::Result<T, Error>;

#[derive(Clone)]
pub(crate) struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    /// Where `bytes` begins in the module.
    start: usize,
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8], start: usize) -> Self {
        Self { bytes, at: 0, start }
    }

    pub fn offset(&self) -> usize {
        self.start + self.at
    }

    pub fn is_empty(&self) -> bool {
        self.at == self.bytes.len()
    }

    pub fn left(&self) -> usize {
        self.bytes.len() - self.at
    }

    pub fn fail<T>(&self, message: &str) -> Result<T> {
        Err(Error { message: String::from(message), offset: self.offset() })
    }

    #[inline]
    pub fn byte(&mut self) -> Result<u8> {
        match self.bytes.get(self.at) {
            Some(&byte) => {
                self.at += 1;
                Ok(byte)
            }
            None => self.fail("unexpected end"),
        }
    }

    pub fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    pub fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        if count > self.left() {
            return self.fail("unexpected end");
        }
        let part = &self.bytes[self.at..self.at + count];
        self.at += count;
        Ok(part)
    }

    /// The next `count` bytes as a reader of their own.
    pub fn part(&mut self, count: usize) -> Result<Reader<'a>> {
        let start = self.offset();
        Ok(Reader::new(self.take(count)?, start))
    }

    #[inline]
    pub fn u32(&mut self) -> Result<u32> {
        let first = self.byte()?;
        if first < 0x80 {
            return Ok(first as u32);
        }
        let mut value = (first & 0x7f) as u32;
        for shift in [7, 14, 21, 28] {
            let byte = self.byte()?;
            if shift == 28 && byte & 0x70 != 0 {
                return self.fail(if byte & 0x80 != 0 { "integer representation too long" } else { "integer too large" });
            }
            value |= ((byte & 0x7f) as u32) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        self.fail("integer representation too long")
    }

    /// A signed number of `bits` bits.
    fn signed(&mut self, bits: u32) -> Result<i64> {
        let mut value = 0i64;
        let mut shift = 0;
        loop {
            let byte = self.byte()?;
            value |= ((byte & 0x7f) as i64) << shift;
            let room = bits - shift;
            shift += 7;
            if room <= 7 {
                if byte & 0x80 != 0 {
                    return self.fail("integer representation too long");
                }
                // The bits that do not fit repeat the sign.
                let rest = ((byte << 1) as i8 >> 1) >> (room - 1);
                if rest != 0 && rest != -1 {
                    return self.fail("integer too large");
                }
            }
            if byte & 0x80 == 0 {
                return Ok(if shift < 64 { value << (64 - shift) >> (64 - shift) } else { value });
            }
        }
    }

    pub fn i32(&mut self) -> Result<i32> {
        Ok(self.signed(32)? as i32)
    }

    pub fn i64(&mut self) -> Result<i64> {
        self.signed(64)
    }

    /// The type of a block: a number, or something negative.
    pub fn i33(&mut self) -> Result<i64> {
        self.signed(33)
    }

    pub fn f32(&mut self) -> Result<u32> {
        let bytes = self.take(4)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    pub fn f64(&mut self) -> Result<u64> {
        let low = self.f32()? as u64;
        Ok(low | (self.f32()? as u64) << 32)
    }

    pub fn name(&mut self) -> Result<String> {
        let length = self.u32()? as usize;
        let bytes = self.take(length)?;
        match core::str::from_utf8(bytes) {
            Ok(name) => Ok(String::from(name)),
            Err(_) => self.fail("malformed UTF-8 encoding"),
        }
    }

    pub fn value_type(&mut self) -> Result<ValType> {
        let byte = self.byte()?;
        match value_type(byte) {
            Some(kind) => Ok(kind),
            None if byte == 0x7b => self.fail("vector instructions are not supported"),
            None => self.fail("malformed value type"),
        }
    }

    pub fn reference_type(&mut self) -> Result<ValType> {
        match self.byte()? {
            0x70 => Ok(ValType::FuncRef),
            0x6f => Ok(ValType::ExternRef),
            _ => self.fail("malformed reference type"),
        }
    }
}

pub(crate) fn value_type(byte: u8) -> Option<ValType> {
    Some(match byte {
        0x7f => ValType::I32,
        0x7e => ValType::I64,
        0x7d => ValType::F32,
        0x7c => ValType::F64,
        0x70 => ValType::FuncRef,
        0x6f => ValType::ExternRef,
        _ => return None,
    })
}
