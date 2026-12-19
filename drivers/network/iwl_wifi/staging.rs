//! Build the non-FSEQ DRAM section map. The target addresses from the
//! firmware are CPU-local offsets and never substitute for host mappings.
//! A staging run alone does not grant the adapter access to any buffers.
extern crate alloc;
use super::preflight::{Result, Sections};
use alloc::vec::Vec;

const ENTRIES: usize = 64;
const PAGE: usize = 4096;
const MAP_BYTES: usize = 3 * ENTRIES * 8;

/// Owns a contiguous run until dropped. Addresses in the staging map are
/// meaningful only within the domain supplied by the allocator.
pub(super) trait Block {
    fn address(&self) -> u64;
    fn bytes(&mut self) -> &mut [u8];
}

pub(super) struct Staged<B> {
    pub map: Vec<u8>,
    pub blocks: Vec<B>,
}

pub(super) fn stage<B: Block>(
    sections: &Sections<'_>,
    mut allocate: impl FnMut(usize) -> Option<B>,
) -> Result<Staged<B>> {
    let groups = [&sections.umac, &sections.lmac, &sections.paging];
    if groups.iter().any(|g| g.is_empty() || g.len() > ENTRIES) {
        return Err("invalid DRAM group length");
    }
    let mut map = Vec::new();
    map.try_reserve_exact(MAP_BYTES)
        .map_err(|_| "DRAM map allocation failed")?;
    map.resize(MAP_BYTES, 0);
    let mut blocks: Vec<B> = Vec::new();
    blocks
        .try_reserve_exact(sections.count())
        .map_err(|_| "DRAM block list allocation failed")?;
    for (group, parts) in groups.into_iter().enumerate() {
        for (index, part) in parts.iter().enumerate() {
            if part.is_empty() || part.len() > 32768 {
                return Err("invalid DRAM section size");
            }
            let pages = part.len().div_ceil(PAGE);
            let mut block = allocate(pages).ok_or("DRAM section allocation failed")?;
            let base = block.address();
            let size = pages * PAGE;
            let end = base
                .checked_add(size as u64)
                .ok_or("DRAM address overflow")?;
            if base == 0 || base % PAGE as u64 != 0 || block.bytes().len() != size {
                return Err("invalid DRAM mapping");
            }
            for previous in &mut blocks {
                let start = previous.address();
                if start < end && base < start + previous.bytes().len() as u64 {
                    return Err("overlapping DRAM mappings");
                }
            }
            let dst = block.bytes();
            dst[..part.len()].copy_from_slice(part);
            dst[part.len()..].fill(0);
            let offset = (group * ENTRIES + index) * 8;
            map[offset..offset + 8].copy_from_slice(&base.to_le_bytes());
            blocks.push(block);
        }
    }
    Ok(Staged { map, blocks })
}
