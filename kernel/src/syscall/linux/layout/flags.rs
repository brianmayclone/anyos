//! Raw Linux open bits, including O_LARGEFILE even where libc defines it as 0.
//! Linux UAPI asm/fcntl.h on arm64 and asm-generic/fcntl.h on x86-64.
//! Apply once on input (openat, openat2, F_SETFL) and once on output
//! (F_GETFL). Preserve unknown bits so the caller can still reject them.

pub const O_DIRECTORY: u64 = 0o040000;
pub const O_NOFOLLOW: u64 = 0o100000;
pub const O_DIRECT: u64 = 0o200000;
pub const O_LARGEFILE: u64 = 0o400000;

// The two pairs of adjacent bits trade places between these ABIs.
const LOW: u64 = O_DIRECTORY | O_NOFOLLOW;
const HIGH: u64 = O_DIRECT | O_LARGEFILE;

pub const fn to_x86_64(flags: u64) -> u64 {
    (flags & !(LOW | HIGH)) | ((flags & LOW) << 2) | ((flags & HIGH) >> 2)
}

pub const fn from_x86_64(flags: u64) -> u64 {
    to_x86_64(flags)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn individual_flags_and_tmpfile() {
        assert_eq!(to_x86_64(O_DIRECTORY), 0x10000);
        assert_eq!(to_x86_64(O_NOFOLLOW), 0x20000);
        assert_eq!(to_x86_64(O_DIRECT), 0x4000);
        assert_eq!(to_x86_64(O_LARGEFILE), 0x8000);
        assert_eq!(to_x86_64(0x400000 | O_DIRECTORY | 2), 0x410002);
    }

    #[test]
    fn all_combinations_and_unrelated_bits() {
        for bits in 0..16u64 {
            for rest in [0, !(LOW | HIGH), 0x8000_0000_0008_0002] {
                let flags = rest | bits << 14;
                assert_eq!(to_x86_64(flags) & !(LOW | HIGH), rest);
                assert_eq!(from_x86_64(to_x86_64(flags)), flags);
                assert_eq!(to_x86_64(from_x86_64(flags)), flags);
            }
        }
    }
}
