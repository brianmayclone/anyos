//! The kernel includes this file as well.
//!
//! Preserve LXE rwx bits in the 16-bit local filesystem mode. The native
//! permission checks continue to use only the three low RMDC nibbles.
//! The high nibble distinguishes explicit modes (including 000) from
//! legacy entries and holds the three execute bits, which have no RMDC
//! equivalent. In particular, execute never implies create or delete.

const POSIX: u16 = 1 << 15;

// The owner D bit is otherwise unused by encoded POSIX directories.
// Native RMDC delete permission here applies to the directory owner only.
pub const STICKY: u16 = 0x400;

pub fn sticky(mode: u16) -> bool {
    mode & (POSIX | STICKY) == POSIX | STICKY
}

pub fn encode(bits: u16, directory: bool) -> u16 {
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

pub fn decode(mode: u16) -> Option<u16> {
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

/// Project native RMDC classes into the mode seen by Linux stat and
/// access. Native read permits directory lookup. Directory writes need
/// create permission. A regular file needs explicit POSIX metadata for
/// execute, never a native read or delete bit.
pub fn native_bits(mode: u16, directory: bool) -> u16 {
    let mut bits = 0;
    for i in 0..3 {
        let class = (mode >> (4 * i)) & 0xf;
        let rwx = if directory {
            ((class & 1) * 5) | ((class & 8) >> 2)
        } else {
            ((class & 1) << 2) | (class & 2)
        };
        bits |= rwx << (3 * i);
    }
    bits
}

/// The rwx bits of a stored mode, for `ls` and other listings.
pub fn shown(mode: u16, directory: bool) -> u16 {
    decode(mode).unwrap_or_else(|| native_bits(mode, directory))
}

/// `rwxr-xr-x`
pub fn text(bits: u16) -> [u8; 9] {
    core::array::from_fn(|i| if bits & (0o400 >> i) != 0 { b"rwx"[i % 3] } else { b'-' })
}

/// What the user types: `644` or `0644` is octal as everywhere, `0xF11`
/// gives the native bits. Returns the mode to store.
pub fn parse(word: &str, directory: bool) -> Option<u16> {
    if let Some(hex) = word.strip_prefix("0x").or_else(|| word.strip_prefix("0X")) {
        return u16::from_str_radix(hex, 16).ok().filter(|mode| *mode <= 0xFFF);
    }
    if word.starts_with('+') {
        return None;
    }
    let bits = u16::from_str_radix(word, 8).ok()?;
    let allowed = if directory { 0o1777 } else { 0o777 };
    (bits & !allowed == 0).then(|| encode(bits, directory))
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
    fn native_permissions_stay_in_their_class() {
        assert_eq!(native_bits(0xf11, true), 0o755);
        assert_eq!(native_bits(0xf11, false), 0o644);
        for mode in 0..=0xfff {
            let file = native_bits(mode, false);
            let dir = native_bits(mode, true);
            assert_eq!(file & 0o111, 0);
            for i in 0..3 {
                let class = (mode >> (4 * i)) & 15;
                assert_eq!((file >> (3 * i)) & 4 != 0, class & 1 != 0);
                assert_eq!((file >> (3 * i)) & 2 != 0, class & 2 != 0);
                assert_eq!((dir >> (3 * i)) & 5, if class & 1 != 0 { 5 } else { 0 });
                assert_eq!((dir >> (3 * i)) & 2 != 0, class & 8 != 0);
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

    #[test]
    fn typed_modes_are_octal() {
        for (word, look, file, folder) in [
            ("644", "rw-r--r--", 0x311, 0x311),
            ("755", "rwxr-xr-x", 0x311, 0xB11),
            ("700", "rwx------", 0x300, 0xB00),
            ("0600", "rw-------", 0x300, 0x300),
        ] {
            for (directory, native) in [(false, file), (true, folder)] {
                let mode = parse(word, directory).unwrap();
                assert_eq!(mode & 0xFFF, native, "{word}");
                assert_eq!(&text(shown(mode, directory)), look.as_bytes(), "{word}");
            }
        }
        assert_eq!(parse("0xF11", false), Some(0xF11));
        assert_eq!(&text(shown(0xF11, true)), b"rwxr-xr-x");
        assert!(sticky(parse("1777", true).unwrap()));
        for bad in ["", "855", "1777", "77777", "+644", "-644", "0x", "0x1000", "u+x"] {
            assert_eq!(parse(bad, false), None, "{bad}");
        }
    }
}
