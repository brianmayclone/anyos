//! PCI IDE region descriptors cannot cross a 64 KiB window.
//! A zero byte count encodes a full window, bit 31 marks the final region.
const END: u32 = 1 << 31;

pub(crate) fn regions(addr: u32, bytes: usize) -> [u32; 4] {
    debug_assert!((512..=65536).contains(&bytes) && bytes % 512 == 0);
    debug_assert!(addr.checked_add((bytes - 1) as u32).is_some());
    let first = bytes.min(65536 - (addr as usize & 0xffff));
    if first == bytes {
        [addr, END | (first as u32 & 0xffff), 0, 0]
    } else {
        [
            addr,
            first as u32,
            addr + first as u32,
            END | (bytes - first) as u32,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn describe_every_supported_sector_count_and_page_alignment() {
        for page in 0..16 {
            let addr = 0x10000 + page * 4096;
            for n in 1..=128 {
                let words = regions(addr, n * 512);
                let mut next = addr;
                for pair in words.chunks_exact(2) {
                    assert_eq!(pair[0], next);
                    let count = match pair[1] & 0xffff {
                        0 => 65536,
                        k => k,
                    };
                    assert_eq!(next >> 16, (next + count - 1) >> 16);
                    next += count;
                    if pair[1] & END != 0 {
                        break;
                    }
                }
                assert_eq!(next - addr, (n * 512) as u32);
            }
        }
        assert_eq!(regions(0xffff0000, 65536), [0xffff0000, END, 0, 0]);
        assert_eq!(
            regions(0x1f000, 65536),
            [0x1f000, 4096, 0x20000, END | 61440]
        );
    }
}
