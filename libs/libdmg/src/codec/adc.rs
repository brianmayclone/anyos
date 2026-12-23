//! Apple Data Compression, used by old images.
use super::{literals, repeat};
use crate::read::{bytes, Result};
use alloc::vec::Vec;

pub fn decode(data: &[u8], limit: usize) -> Result<Vec<u8>> {
    let (mut out, mut at) = (Vec::new(), 0);
    while at < data.len() && out.len() < limit {
        let op = data[at] as usize;
        if op & 0x80 != 0 {
            let len = (op & 0x7f) + 1;
            literals(&mut out, bytes(data, at + 1, len)?, limit)?;
            at += 1 + len;
        } else if op & 0x40 != 0 {
            let d = bytes(data, at + 1, 2)?;
            repeat(&mut out, ((d[0] as usize) << 8 | d[1] as usize) + 1, (op & 0x3f) + 4, limit)?;
            at += 3;
        } else {
            let low = bytes(data, at + 1, 1)?[0] as usize;
            repeat(&mut out, ((op & 3) << 8 | low) + 1, (op >> 2) + 3, limit)?;
            at += 2;
        }
    }
    Ok(out)
}
