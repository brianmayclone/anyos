//! Single-group native CoreFS. Keep the existing bitmap area and metadata
//! layout. Never place a redundant superblock on allocated file data.
use super::*;
use corefs_core::storage::ondisk::{
    bitmap::Bitmap,
    checksum::Crc32c,
    layout::*,
    superblock::{Superblock, STATE_CLEAN},
};
use table::Part;

pub fn resize(d: &impl Disk, p: Part, requested: u64, plan: &mut Plan) -> Result<()> {
    let old = p.sectors / 8;
    let new = requested / 8;
    let max = new.max(old);
    if p.sectors % 8 != 0
        || requested % 8 != 0
        || old == new
        || old.min(new) < MIN_VOLUME_BLOCKS
        || p.protected
        || p.active
        || p.start.checked_add(max * 8).is_none_or(|v| v > d.sectors())
    {
        return Err("CoreFS requires a different, block-aligned size.");
    }
    let bytes = read(d, p.start + 8, 8)?;
    let mut sb = Superblock::decode_block(&bytes).map_err(|_| CORRUPT)?;
    if sb.total_blocks != old
        || sb.state != STATE_CLEAN
        || sb.block_size as u64 != BLOCK_SIZE
        || sb.feature_incompat & !FEATURE_INCOMPAT_PAYLOAD_INODE != 0
        || sb.feature_ro_compat != 0
        || sb.secondary_superblock_block != old - 1
        || sb.tertiary_superblock_block != old / 2
        || sb.block_bitmap_start != 2
        || sb.block_bitmap_blocks != old.div_ceil(BITS_PER_BITMAP_BLOCK)
        || sb.data_start < 2 + sb.block_bitmap_blocks
        || sb.data_start >= old.min(new) / 2
        || sb.encode_block() != bytes
    {
        return Err(CORRUPT);
    }
    // Also reject corrupted offsets that would place file metadata under
    // a future superblock. Bound untrusted geometry before adding fields.
    if sb.total_inodes > old * INODES_PER_BLOCK || sb.journal_blocks > old {
        return Err(CORRUPT);
    }
    let geometry = LayoutGeometry::plan(LayoutParams {
        total_blocks: old,
        inode_count: sb.total_inodes,
        journal_blocks: sb.journal_blocks,
    })
    .map_err(|_| CORRUPT)?;
    if geometry.data_start != sb.data_start
        || geometry.journal_start != sb.journal_start
        || geometry.inode_bitmap_start != sb.inode_bitmap_start
        || geometry.inode_bitmap_blocks != sb.inode_bitmap_blocks
        || geometry.inode_table_start != sb.inode_table_start
        || geometry.inode_table_blocks != sb.inode_table_blocks
    {
        return Err(CORRUPT);
    }
    if sb.block_bitmap_blocks != new.div_ceil(BITS_PER_BITMAP_BLOCK) {
        return Err("The requested size would change the CoreFS bitmap layout.");
    }
    let bitmap = read(
        d,
        p.start + sb.block_bitmap_start * 8,
        sb.block_bitmap_blocks * 8,
    )?;
    if Crc32c::hash(&bitmap) != sb.block_bitmap_crc || bitmap.len() > LIMIT / 2 {
        return Err(CORRUPT);
    }
    let mut bits = Bitmap::from_bytes(bitmap, max).map_err(|_| CORRUPT)?;
    if bits.popcount().checked_add(sb.free_blocks) != Some(old) {
        return Err(CORRUPT);
    }
    for b in [old - 1, old / 2] {
        if read(d, p.start + 8 * b, 8)? != bytes || !bits.clear(b).map_err(|_| CORRUPT)? {
            return Err(CORRUPT);
        }
    }
    for b in new.min(old)..max {
        if bits.is_set(b).map_err(|_| CORRUPT)? {
            return Err("CoreFS has occupied blocks beyond the requested boundary.");
        }
    }
    for b in [new - 1, new / 2] {
        if !bits.set(b).map_err(|_| CORRUPT)? {
            return Err("A file occupies the future CoreFS backup superblock.");
        }
    }
    sb.total_blocks = new;
    sb.free_blocks = new.checked_sub(bits.popcount()).ok_or(CORRUPT)?;
    sb.secondary_superblock_block = new - 1;
    sb.tertiary_superblock_block = new / 2;
    sb.block_bitmap_crc = Crc32c::hash(bits.as_bytes());
    let updated = sb.encode_block();
    plan.stage(
        d,
        p.start + sb.block_bitmap_start * 8,
        bits.as_bytes().to_vec(),
    )?;
    for b in [new - 1, new / 2, 1] {
        plan.stage(d, p.start + 8 * b, updated.clone())?;
    }
    Ok(())
}
