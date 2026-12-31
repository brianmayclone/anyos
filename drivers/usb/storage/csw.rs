// SPDX-License-Identifier: MIT
//! Bulk-only transport Command Status Wrapper.

pub(super) const SIZE: usize = 13;

pub(super) fn residue(bytes: &[u8], expected_tag: u32) -> Result<u32, &'static str> {
    let [a, b, c, d, t0, t1, t2, t3, r0, r1, r2, r3, status] = *bytes else {
        return Err("CSW invalid length");
    };
    if [a, b, c, d] != *b"USBS" {
        return Err("CSW bad signature");
    }
    if u32::from_le_bytes([t0, t1, t2, t3]) != expected_tag {
        return Err("CSW tag mismatch");
    }
    if status != 0 {
        return Err("CSW command failed");
    }
    Ok(u32::from_le_bytes([r0, r1, r2, r3]))
}
