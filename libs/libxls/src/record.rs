//! The stream is a list of records: number, length, content. Long ones go on in `CONTINUE` records.
use crate::Error;
use alloc::vec::Vec;

const CONTINUE: u16 = 0x3C;

pub struct Records<'a> {
    bytes: &'a [u8],
    at: usize,
}

pub struct Record<'a> {
    pub kind: u16,
    pub data: Data<'a>,
}

/// The content of one record.
#[derive(Clone)]
pub struct Data<'a> {
    now: &'a [u8],
    /// The `CONTINUE` records, the next one last
    more: Vec<&'a [u8]>,
}

impl<'a> Records<'a> {
    pub fn new(bytes: &'a [u8], at: usize) -> Self {
        Records { bytes, at }
    }

    fn one(&mut self) -> Option<(u16, &'a [u8])> {
        let head = self.bytes.get(self.at..self.at + 4)?;
        let (kind, length) = (u16::from_le_bytes([head[0], head[1]]), u16::from_le_bytes([head[2], head[3]]) as usize);
        let data = self.bytes.get(self.at + 4..self.at + 4 + length)?;
        self.at += 4 + length;
        Some((kind, data))
    }

    pub fn next(&mut self) -> Option<Record<'a>> {
        let (kind, now) = self.one()?;
        let mut more = Vec::new();
        while self.bytes.get(self.at..self.at + 2) == Some(&CONTINUE.to_le_bytes()) {
            more.push(self.one()?.1);
        }
        more.reverse();
        Some(Record { kind, data: Data { now, more } })
    }
}

impl<'a> Data<'a> {
    pub fn new(now: &'a [u8]) -> Self {
        Data { now, more: Vec::new() }
    }

    /// Goes on in the next `CONTINUE` record.
    pub fn next_part(&mut self) -> Result<(), Error> {
        self.now = self.more.pop().ok_or(Error::Damaged)?;
        Ok(())
    }

    pub fn is_empty(&self) -> bool {
        self.now.is_empty() && self.more.iter().all(|part| part.is_empty())
    }

    /// Bytes that lie in one part.
    pub fn take(&mut self, count: usize) -> Result<&'a [u8], Error> {
        while self.now.is_empty() && count > 0 {
            self.next_part()?;
        }
        if count > self.now.len() {
            return Err(Error::Damaged);
        }
        let (taken, rest) = self.now.split_at(count);
        self.now = rest;
        Ok(taken)
    }

    /// Passes over bytes, across the parts.
    pub fn skip(&mut self, mut count: usize) -> Result<(), Error> {
        while count > self.now.len() {
            count -= self.now.len();
            self.next_part()?;
        }
        self.now = &self.now[count..];
        Ok(())
    }

    /// What is left in this part.
    pub fn rest(&mut self) -> &'a [u8] {
        core::mem::take(&mut self.now)
    }

    pub fn left(&self) -> usize {
        self.now.len()
    }

    pub fn u8(&mut self) -> Result<u8, Error> {
        Ok(self.take(1)?[0])
    }

    pub fn u16(&mut self) -> Result<u16, Error> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    pub fn u32(&mut self) -> Result<u32, Error> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn f64(&mut self) -> Result<f64, Error> {
        let b = self.take(8)?;
        let number = f64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
        if number.is_finite() { Ok(number) } else { Err(Error::Damaged) }
    }
}
