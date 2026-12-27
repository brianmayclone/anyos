//! Linux asm-generic/stat.h for AArch64 LP64. This is the ordinary stat
//! record used by newfstatat and fstat. statx uses a different, common ABI.

pub const SIZE: usize = 128;
pub const X86_64_SIZE: usize = 144;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stat {
    pub dev: u64,
    pub ino: u64,
    pub mode: u32,
    pub nlink: u32,
    pub uid: u32,
    pub gid: u32,
    pub rdev: u64,
    pad1: u64,
    pub size: i64,
    pub blksize: i32,
    pad2: u32,
    pub blocks: i64,
    pub atime: i64,
    pub atime_nsec: u64,
    pub mtime: i64,
    pub mtime_nsec: u64,
    pub ctime: i64,
    pub ctime_nsec: u64,
    unused: [u32; 2],
}

const _: () = {
    use core::mem::{align_of, offset_of, size_of};
    assert!(size_of::<Stat>() == SIZE);
    assert!(align_of::<Stat>() == 8);
    assert!(offset_of!(Stat, dev) == 0);
    assert!(offset_of!(Stat, ino) == 8);
    assert!(offset_of!(Stat, mode) == 16);
    assert!(offset_of!(Stat, nlink) == 20);
    assert!(offset_of!(Stat, uid) == 24);
    assert!(offset_of!(Stat, gid) == 28);
    assert!(offset_of!(Stat, rdev) == 32);
    assert!(offset_of!(Stat, size) == 48);
    assert!(offset_of!(Stat, blksize) == 56);
    assert!(offset_of!(Stat, blocks) == 64);
    assert!(offset_of!(Stat, atime) == 72);
    assert!(offset_of!(Stat, atime_nsec) == 80);
    assert!(offset_of!(Stat, mtime) == 88);
    assert!(offset_of!(Stat, mtime_nsec) == 96);
    assert!(offset_of!(Stat, ctime) == 104);
    assert!(offset_of!(Stat, ctime_nsec) == 112);
    assert!(offset_of!(Stat, unused) == 120);
};

impl Stat {
    /// Convert a local copy. Return None (EOVERFLOW) if an x86-64 value
    /// does not fit the narrower link count or signed block size.
    pub fn from_x86_64(bytes: &[u8; X86_64_SIZE]) -> Option<Self> {
        let word = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
        let long = |i: usize| u64::from_le_bytes(bytes[i..i + 8].try_into().unwrap());
        Some(Self {
            dev: long(0),
            ino: long(8),
            mode: word(24),
            nlink: long(16).try_into().ok()?,
            uid: word(28),
            gid: word(32),
            rdev: long(40),
            size: long(48) as i64,
            blksize: (long(56) as i64).try_into().ok()?,
            blocks: long(64) as i64,
            atime: long(72) as i64,
            atime_nsec: long(80),
            mtime: long(88) as i64,
            mtime_nsec: long(96),
            ctime: long(104) as i64,
            ctime_nsec: long(112),
            ..Self::default()
        })
    }

    /// Always emit zero padding, including when a link count was replaced.
    pub fn to_bytes(&self) -> [u8; SIZE] {
        let mut bytes = [0; SIZE];
        macro_rules! field {
            ($name:ident) => {{
                let offset = core::mem::offset_of!(Stat, $name);
                let value = self.$name.to_le_bytes();
                bytes[offset..offset + value.len()].copy_from_slice(&value);
            }};
        }
        field!(dev);
        field!(ino);
        field!(mode);
        field!(nlink);
        field!(uid);
        field!(gid);
        field!(rdev);
        field!(size);
        field!(blksize);
        field!(blocks);
        field!(atime);
        field!(atime_nsec);
        field!(mtime);
        field!(mtime_nsec);
        field!(ctime);
        field!(ctime_nsec);
        bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_and_padding() {
        let mut src = [0xa5; X86_64_SIZE];
        src[16..24].copy_from_slice(&0x87654321u64.to_le_bytes());
        src[24..28].copy_from_slice(&0o100644u32.to_le_bytes());
        src[28..32].copy_from_slice(&101u32.to_le_bytes());
        src[32..36].copy_from_slice(&102u32.to_le_bytes());
        src[40..48].copy_from_slice(&0x123456789abcdef0u64.to_le_bytes());
        src[56..64].copy_from_slice(&4096i64.to_le_bytes());
        for i in 8..15 {
            src[i * 8..i * 8 + 8].copy_from_slice(&(-(i as i64)).to_le_bytes());
        }
        let mut stat = Stat::from_x86_64(&src).unwrap();
        assert_eq!(stat.nlink, 0x87654321);
        assert_eq!(stat.atime, -9);
        let b = stat.to_bytes();
        assert_eq!(&b[..16], &src[..16]);
        assert_eq!(&b[16..20], &src[24..28]);
        assert_eq!(&b[20..24], &src[16..20]);
        assert_eq!(&b[24..32], &src[28..36]);
        assert_eq!(&b[32..40], &src[40..48]);
        assert_eq!(&b[40..48], &[0; 8]);
        assert_eq!(&b[48..60], &src[48..60]);
        assert_eq!(&b[60..64], &[0; 4]);
        assert_eq!(&b[64..120], &src[64..120]);
        assert_eq!(&b[120..], &[0; 8]);
        stat.nlink = 7;
        assert_eq!(&stat.to_bytes()[20..24], &7u32.to_le_bytes());
    }

    #[test]
    fn reject_truncation() {
        let mut src = [0; X86_64_SIZE];
        src[20] = 1;
        assert!(Stat::from_x86_64(&src).is_none());
        src[20] = 0;
        for value in [i32::MIN as i64, i32::MAX as i64, i32::MIN as i64 - 1, i32::MAX as i64 + 1] {
            src[56..64].copy_from_slice(&value.to_le_bytes());
            assert_eq!(Stat::from_x86_64(&src).is_some(), i32::try_from(value).is_ok());
        }
    }
}
