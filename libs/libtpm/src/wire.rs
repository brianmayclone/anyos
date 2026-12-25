//! The byte format of commands and answers. All numbers are big endian.
use crate::codes::{rc, Rc};
use alloc::vec::Vec;

/// Reads what the guest sent. Every read checks the length.
#[derive(Clone, Copy)]
pub(crate) struct Reader<'a>(pub &'a [u8]);

impl<'a> Reader<'a> {
    pub fn bytes(&mut self, count: usize) -> Rc<&'a [u8]> {
        if count > self.0.len() {
            return Err(rc::INSUFFICIENT);
        }
        let (head, rest) = self.0.split_at(count);
        self.0 = rest;
        Ok(head)
    }

    pub fn array<const N: usize>(&mut self) -> Rc<[u8; N]> {
        Ok(self.bytes(N)?.try_into().unwrap_or([0; N]))
    }

    pub fn u8(&mut self) -> Rc<u8> {
        Ok(self.array::<1>()?[0])
    }

    pub fn u16(&mut self) -> Rc<u16> {
        Ok(u16::from_be_bytes(self.array()?))
    }

    pub fn u32(&mut self) -> Rc<u32> {
        Ok(u32::from_be_bytes(self.array()?))
    }

    pub fn u64(&mut self) -> Rc<u64> {
        Ok(u64::from_be_bytes(self.array()?))
    }

    pub fn flag(&mut self) -> Rc<bool> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(rc::VALUE),
        }
    }

    /// Bytes with their length in front.
    pub fn sized(&mut self) -> Rc<&'a [u8]> {
        let count = self.u16()?;
        self.bytes(count as usize)
    }

    /// Like `sized`, for values with a natural limit.
    pub fn limited(&mut self, limit: usize) -> Rc<Vec<u8>> {
        let data = self.sized()?;
        if data.len() > limit {
            return Err(rc::SIZE);
        }
        Ok(data.to_vec())
    }

    pub fn end(&self) -> Rc<()> {
        if self.0.is_empty() { Ok(()) } else { Err(rc::SIZE) }
    }
}

/// Appends values in the format of the TPM.
pub(crate) trait Put {
    fn u8(&mut self, value: u8) -> &mut Self;
    fn u16(&mut self, value: u16) -> &mut Self;
    fn u32(&mut self, value: u32) -> &mut Self;
    fn u64(&mut self, value: u64) -> &mut Self;
    fn raw(&mut self, value: &[u8]) -> &mut Self;
    fn sized(&mut self, value: &[u8]) -> &mut Self;
}

impl Put for Vec<u8> {
    fn u8(&mut self, value: u8) -> &mut Self {
        self.push(value);
        self
    }
    fn u16(&mut self, value: u16) -> &mut Self {
        self.raw(&value.to_be_bytes())
    }
    fn u32(&mut self, value: u32) -> &mut Self {
        self.raw(&value.to_be_bytes())
    }
    fn u64(&mut self, value: u64) -> &mut Self {
        self.raw(&value.to_be_bytes())
    }
    fn raw(&mut self, value: &[u8]) -> &mut Self {
        self.extend_from_slice(value);
        self
    }
    fn sized(&mut self, value: &[u8]) -> &mut Self {
        self.u16(value.len() as u16).raw(value)
    }
}

pub(crate) fn sized(value: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(value.len() + 2);
    out.sized(value);
    out
}
