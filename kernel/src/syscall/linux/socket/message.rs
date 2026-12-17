//! Linux socket messages. msghdr has seven word-sized slots (the length of
//! the name and the flags are always u32), iovec has two. cmsghdr starts
//! with a size_t followed by two ints and is aligned like size_t.
use super::*;

pub(super) struct Message {
    ptr: u64,
    word: usize,
    pub name: u64,
    pub namelen: u64,
    pub count: u64,
    pub control: u64,
    pub capacity: usize,
    iov: u64,
}

impl Message {
    fn fits(word: usize, ptr: u64, len: u64) -> bool {
        word == 8 || len <= (1u64 << 32).saturating_sub(ptr)
    }

    pub fn read(ptr: u64, receive: bool) -> Result<Self, i32> {
        let word = if compat32() { 4 } else { 8 };
        let size = (word * 7) as u64;
        if ptr == 0
            || !Self::fits(word, ptr, size)
            || !(if receive {
                handlers::helpers::is_user_range_writable(ptr, size)
            } else {
                handlers::helpers::is_user_range_accessible(ptr, size)
            })
        {
            return Err(EFAULT);
        }
        let field = |idx: usize| unsafe {
            let at = ptr + (idx * word) as u64;
            if word == 4 || idx == 1 {
                (at as *const u32).read_unaligned() as u64
            } else {
                read_u64(at, 0)
            }
        };
        let iov = field(2);
        let count = field(3);
        if count > 1024 {
            return Err(EINVAL);
        }
        let bytes = count * (word * 2) as u64;
        if count != 0
            && (iov == 0
                || !Self::fits(word, iov, bytes)
                || !handlers::helpers::is_user_range_accessible(iov, bytes))
        {
            return Err(EFAULT);
        }
        let control = field(4);
        let capacity = field(5);
        if !Self::fits(word, control, capacity) {
            return Err(EFAULT);
        }
        Ok(Self {
            ptr,
            word,
            name: field(0),
            namelen: field(1),
            iov,
            count,
            control,
            capacity: capacity as usize,
        })
    }

    pub fn vector(&self, index: u64) -> Result<(u64, u64), i32> {
        debug_assert!(index < self.count);
        let offset = index * (self.word * 2) as u64;
        let first = unsafe { read_u64(self.iov, offset) };
        let (base, len) = if self.word == 4 {
            (first as u32 as u64, first >> 32)
        } else {
            (first, unsafe { read_u64(self.iov, offset + 8) })
        };
        if !Self::fits(self.word, base, len) {
            return Err(EFAULT);
        }
        Ok((base, len))
    }

    pub fn namelen_ptr(&self) -> u64 {
        self.ptr + self.word as u64
    }

    pub fn finish(&self, used: usize, flags: u32) -> Result<(), i32> {
        let offset = self.ptr + 5 * self.word as u64;
        let mut bytes = [0; 12];
        bytes[..self.word].copy_from_slice(&used.to_ne_bytes()[..self.word]);
        bytes[self.word..self.word + 4].copy_from_slice(&flags.to_ne_bytes());
        if !handlers::helpers::copy_to_user_bytes(offset, &bytes[..self.word + 4], bytes.len()) {
            return Err(EFAULT);
        }
        Ok(())
    }

    pub fn header_len(&self) -> usize {
        self.word + 8
    }

    pub fn aligned(&self, size: usize) -> usize {
        align_up(size, self.word)
    }

    pub fn read_cmsg(&self, bytes: &[u8]) -> Result<(usize, u32, u32), i32> {
        if bytes.len() < self.header_len() {
            return Err(EINVAL);
        }
        let mut len = [0; 8];
        len[..self.word].copy_from_slice(&bytes[..self.word]);
        let fields = &bytes[self.word..];
        Ok((
            usize::from_ne_bytes(len),
            u32::from_ne_bytes(fields[..4].try_into().unwrap()),
            u32::from_ne_bytes(fields[4..8].try_into().unwrap()),
        ))
    }

    pub fn write_cmsg(&self, out: &mut [u8], kind: u32, size: usize) {
        self.write_cmsg_level(out, SOL_SOCKET as u32, kind, size)
    }

    pub fn write_cmsg_level(&self, out: &mut [u8], level: u32, kind: u32, size: usize) {
        out[..self.word].copy_from_slice(&size.to_ne_bytes()[..self.word]);
        out[self.word..self.word + 4].copy_from_slice(&level.to_ne_bytes());
        out[self.word + 4..self.word + 8].copy_from_slice(&kind.to_ne_bytes());
    }
}
