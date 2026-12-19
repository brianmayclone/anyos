//! Preserve LXE rwx bits in the 16-bit local filesystem mode. The native
//! permission checks continue to use only the three low RMDC nibbles.
//! The high nibble distinguishes explicit modes (including 000) from
//! legacy entries and holds the three execute bits, which have no RMDC
//! equivalent. In particular, execute never implies create or delete.

const POSIX: u16 = 1 << 15;

// The owner D bit is otherwise unused by encoded POSIX directories.
// Native RMDC delete permission here applies to the directory owner only.
pub(crate) const STICKY: u16 = 0x400;

pub(crate) fn sticky(mode: u16) -> bool {
    mode & (POSIX | STICKY) == POSIX | STICKY
}

pub(crate) fn encode(bits: u16, directory: bool) -> u16 {
    let mut mode = POSIX;
    if directory && bits & 0o1000 != 0 {
        mode |= STICKY;
    }
    for i in 0..3 {
        let rwx = (bits >> (3 * i)) & 7;
        let mut native = ((rwx & 4) >> 2) | (rwx & 2);
        if directory && rwx & 3 == 3 {
            native |= 8; // Create requires both write and search.
        }
        mode |= (native << (4 * i)) | ((rwx & 1) << (12 + i));
    }
    mode
}

pub(crate) fn decode(mode: u16) -> Option<u16> {
    if mode & POSIX == 0 {
        return None;
    }
    let mut bits = 0;
    for i in 0..3 {
        let native = mode >> (4 * i);
        let rwx = ((native & 1) << 2) | (native & 2) | ((mode >> (12 + i)) & 1);
        bits |= rwx << (3 * i);
    }
    Some(bits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sticky_is_only_explicit_directory_metadata() {
        assert!(!sticky(0xFFF));
        assert!(!sticky(encode(0o1777, false)));
        for bits in 0..=0o777 {
            let mode = encode(0o1000 | bits, true);
            assert!(sticky(mode));
            assert_eq!(mode ^ encode(bits, true), STICKY);
            assert_eq!(decode(mode), Some(bits));
        }
    }

    #[test]
    fn every_permission_round_trips_without_changing_native_class() {
        for directory in [false, true] {
            for bits in 0..=0o777 {
                let mode = encode(bits, directory);
                assert_eq!(decode(mode), Some(bits));
                for i in 0..3 {
                    let rwx = bits >> (3 * i);
                    let native = mode >> (4 * i);
                    assert_eq!(native & 1 != 0, rwx & 4 != 0);
                    assert_eq!(native & 2 != 0, rwx & 2 != 0);
                    assert_eq!(native & 4, 0);
                    assert_eq!(native & 8 != 0, directory && rwx & 3 == 3);
                }
            }
        }
    }

    #[test]
    fn legacy_entries_and_explicit_zero_are_distinct() {
        for native in 0..=0xfff {
            assert_eq!(decode(native), None);
        }
        assert_eq!(encode(0, false), POSIX);
        assert_eq!(encode(0o755, false) & 0xfff, 0x311);
        assert_eq!(encode(0o100, false) & 0xfff, 0);
    }
}
