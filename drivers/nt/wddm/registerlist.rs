// SPDX-License-Identifier: MIT
//! Which registers of its card a driver may name in a memory list
//! (`MmAllocateMdlForIoSpace`). Only numbers, so that it can be tested alone.
const UNSUPPORTED: u32 = 0xc000_00bb;
const INVALID: u32 = 0xc000_000d;

/// Start and length of all entries together. Each is a physical address with a
/// length, whole pages. Lists are always mapped here, so the entries have to lie
/// side by side, and inside one of the `ranges` (start and length) of the card.
pub fn whole(entries: &[[u64; 2]], ranges: &[(u64, u64)]) -> Result<(u64, u32), u32> {
    let start = entries.first().ok_or(INVALID)?[0];
    let mut end = start;
    for &[address, bytes] in entries {
        if bytes == 0 || (address | bytes) & 4095 != 0 {
            return Err(INVALID);
        }
        if address != end {
            return Err(UNSUPPORTED);
        }
        end = end.checked_add(bytes).ok_or(INVALID)?;
    }
    let inside = ranges.iter().any(|(base, bytes)| start >= *base && end <= base.saturating_add(*bytes));
    let bytes = u32::try_from(end - start).map_err(|_| INVALID)?;
    if inside { Ok((start, bytes)) } else { Err(INVALID) }
}
