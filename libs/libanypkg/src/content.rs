//! The files of a package, one after another, in blocks of 1 MiB. Before each
//! block stands its length in the package. The highest bit marks a block that
//! is not compressed.
use crate::{Item, Package, Result, Source, DAMAGED};
use alloc::{vec, vec::Vec};
use libtls::crypto::sha256::Sha256;

pub(crate) const BLOCK: usize = 1 << 20;
pub(crate) const PLAIN: u32 = 1 << 31;

/// Hands the content to `take`, in the order of the manifest: the item, a part
/// of its bytes, and whether that was the last one. A file is only good after
/// its last part, a package after the function returns.
pub fn unpack<S: Source + ?Sized>(
    source: &S,
    package: &Package,
    take: &mut dyn FnMut(&Item, &[u8], bool) -> Result<()>,
) -> Result<()> {
    let mut at = package.head.len() as u64;
    let mut left = package.manifest.bytes();
    let mut block: Vec<u8> = Vec::new();
    let mut used = 0;
    for item in &package.manifest.items {
        let Item::File { size, sha256, .. } = item else {
            take(item, &[], true)?;
            continue;
        };
        let mut open = *size;
        let mut sum = Sha256::new();
        loop {
            if open > 0 && used == block.len() {
                let length = left.min(BLOCK as u64) as usize;
                block = next(source, &mut at, length)?;
                left -= length as u64;
                used = 0;
            }
            let part = &block[used..][..open.min((block.len() - used) as u64) as usize];
            sum.update(part);
            open -= part.len() as u64;
            used += part.len();
            if open == 0 {
                if sum.finalize() != *sha256 {
                    return Err(DAMAGED);
                }
                take(item, part, true)?;
                break;
            }
            take(item, part, false)?;
        }
    }
    if at == source.len() { Ok(()) } else { Err(DAMAGED) }
}
fn next<S: Source + ?Sized>(source: &S, at: &mut u64, length: usize) -> Result<Vec<u8>> {
    let mut head = [0; 4];
    if !source.read_at(*at, &mut head) {
        return Err(DAMAGED);
    }
    let head = u32::from_le_bytes(head);
    let packed = (head & !PLAIN) as usize;
    // A block that grew would have been stored as it is.
    if packed > length {
        return Err(DAMAGED);
    }
    let mut data = vec![0; packed];
    if !source.read_at(*at + 4, &mut data) {
        return Err(DAMAGED);
    }
    *at += 4 + packed as u64;
    let data = if head & PLAIN != 0 { Some(data) } else { libzip::inflate::inflate_with_output_capacity(&data, length, length) };
    data.filter(|d| d.len() == length).ok_or(DAMAGED)
}

