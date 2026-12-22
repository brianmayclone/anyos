//! Card capacity from the CSD register (SD Physical Layer, section 5.3).

/// Number of 512-byte sectors. `r` holds the 136-bit response as the host
/// controller stores it: without the CRC byte, so bit 8 of the CSD is bit 0.
pub fn sectors(r: &[u32; 4]) -> Option<u64> {
    match (r[3] >> 22) & 3 {
        // SDSC: (C_SIZE + 1) * 2^(C_SIZE_MULT + 2) blocks of 2^READ_BL_LEN
        0 => {
            let block = (r[2] >> 8) & 0xF;
            let size = ((r[2] & 3) << 10) | (r[1] >> 22);
            let mult = (r[1] >> 7) & 7;
            if !(9..=11).contains(&block) {
                return None;
            }
            Some((size as u64 + 1) << (mult + 2 + block - 9))
        }
        // SDHC and SDXC: (C_SIZE + 1) * 512 KiB
        1 => Some((((r[1] >> 8) & 0x3F_FFFF) as u64 + 1) * 1024),
        _ => None,
    }
}
