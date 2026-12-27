//! Reader for 64-bit Mach-O images.
//!
//! Input is untrusted. Every offset is checked against the slice it points
//! into, all arithmetic on file values is checked, and the crate contains no
//! unsafe code. It has no knowledge of the process it is used in: callers map
//! the segments and apply the reported fixups themselves.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
extern crate alloc;

mod exports;
mod fixups;
mod image;
mod read;

pub use exports::{Export, ExportKind};
pub use fixups::{Bind, Fixup, Ordinal, PointerAuth};
pub use image::{Dylib, DylibKind, Entry, Image, Section, Segment, Symbol};
pub use read::Error;

use read::{be32, be64, le32, Result};

pub const CPU_X86_64: u32 = 0x0100_0007;
pub const CPU_ARM64: u32 = 0x0100_000c;

const FAT_MAGIC: u32 = 0xcafe_babe;
const FAT_MAGIC_64: u32 = 0xcafe_babf;
const MH_MAGIC_64: u32 = 0xfeed_facf;

/// One architecture inside a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slice {
    pub cpu: u32,
    pub subtype: u32,
    pub offset: u64,
    pub size: u64,
}

/// Lists the architectures of a thin or universal file.
pub fn slices(data: &[u8]) -> Result<alloc::vec::Vec<Slice>> {
    slices_in(data, data.len() as u64)
}

/// The same for the beginning of a file of `len` bytes. 4 KiB are enough.
pub fn slices_in(data: &[u8], len: u64) -> Result<alloc::vec::Vec<Slice>> {
    let mut out = alloc::vec::Vec::new();
    let magic = be32(data, 0)?;
    if magic != FAT_MAGIC && magic != FAT_MAGIC_64 {
        if le32(data, 0)? != MH_MAGIC_64 {
            return Err(Error::NotMachO);
        }
        out.push(Slice {
            cpu: le32(data, 4)?,
            subtype: le32(data, 8)?,
            offset: 0,
            size: len,
        });
        return Ok(out);
    }
    let count = be32(data, 4)?;
    // Java class files share this magic. Their version number lands here.
    if count == 0 || count > 32 {
        return Err(Error::NotMachO);
    }
    for i in 0..count as usize {
        let slice = if magic == FAT_MAGIC_64 {
            let at = 8 + i * 32;
            Slice {
                cpu: be32(data, at)?,
                subtype: be32(data, at + 4)?,
                offset: be64(data, at + 8)?,
                size: be64(data, at + 16)?,
            }
        } else {
            let at = 8 + i * 20;
            Slice {
                cpu: be32(data, at)?,
                subtype: be32(data, at + 4)?,
                offset: be32(data, at + 8)? as u64,
                size: be32(data, at + 12)? as u64,
            }
        };
        let end = slice.offset.checked_add(slice.size).ok_or(Error::Range)?;
        if end > len {
            return Err(Error::Truncated);
        }
        out.push(slice);
    }
    Ok(out)
}

/// Select a native ARM64 image from a complete thin or universal file.
/// Prefer generic ARM64 over ARMv8 and arm64e. The loader still parses the
/// selected image's load commands with [Image::parse].
pub fn arm64_slice(data: &[u8]) -> Result<Slice> {
    // The high byte contains capabilities, not the base CPU subtype.
    const BASE: u32 = 0x00ff_ffff;
    let selected = slices(data)?
        .into_iter()
        .filter(|s| s.cpu == CPU_ARM64)
        .min_by_key(|s| s.subtype & BASE)
        .ok_or(Error::Unsupported("no ARM64 slice"))?;

    // Check the header inside the selected range. A universal directory
    // alone does not establish that the image contains ARM64 instructions.
    let offset = usize::try_from(selected.offset).map_err(|_| Error::Range)?;
    let size = usize::try_from(selected.size).map_err(|_| Error::Range)?;
    let header = read::bytes(read::bytes(data, offset, size)?, 0, 32)?;
    if le32(header, 0)? != MH_MAGIC_64 {
        return Err(Error::NotMachO);
    }
    if le32(header, 4)? != CPU_ARM64 || le32(header, 8)? & BASE != selected.subtype & BASE {
        return Err(Error::Malformed("ARM64 slice header disagrees with directory"));
    }
    Ok(selected)
}
