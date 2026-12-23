//! Decompression. Every decoder stops at the given output size.
pub mod adc;
pub mod bzip2;
pub mod lzfse;

use crate::read::{Error, Result};
use alloc::vec::Vec;

pub fn zlib(data: &[u8], limit: usize) -> Result<Vec<u8>> {
    libzip::zlib::zlib_decompress_with_limit(data, limit).ok_or(Error::Damaged("zlib data"))
}

pub fn xz(data: &[u8], limit: usize) -> Result<Vec<u8>> {
    libzip::xz::xz_decompress_with_limit(data, limit).ok_or(Error::Damaged("LZMA data"))
}

/// Appends `len` bytes starting `distance` bytes before the end.
pub(crate) fn repeat(out: &mut Vec<u8>, distance: usize, len: usize, limit: usize) -> Result<()> {
    if distance == 0 || distance > out.len() || len > limit - out.len().min(limit) {
        return Err(Error::Damaged("match outside of the data"));
    }
    let from = out.len() - distance;
    if distance >= len {
        out.extend_from_within(from..from + len);
    } else {
        for i in 0..len {
            out.push(out[from + i]);
        }
    }
    Ok(())
}

pub(crate) fn literals(out: &mut Vec<u8>, data: &[u8], limit: usize) -> Result<()> {
    if data.len() > limit - out.len().min(limit) {
        return Err(Error::Damaged("more data than announced"));
    }
    out.extend_from_slice(data);
    Ok(())
}
