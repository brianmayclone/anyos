//! Exclusive session for an input-only USB game controller.
//! Tokens identify one connection and must never be saved to a profile.
use libsyscall::{syscall4, SYS_AVM_GAMEPAD};

#[derive(Default, Debug, Clone, Copy)]
pub struct Candidate {
    pub token: u32,
    pub vendor: u16,
    pub product: u16,
}
pub fn available(out: &mut [Candidate; 8]) -> usize {
    let mut buffer = [0u8; 64];
    let len = syscall4(SYS_AVM_GAMEPAD, 0, 0, buffer.as_mut_ptr() as u64, 64) as usize;
    if len > 64 || len % 8 != 0 {
        return 0;
    }
    for (device, b) in out.iter_mut().zip(buffer[..len].chunks_exact(8)) {
        *device = Candidate {
            token: u32::from_le_bytes(b[0..4].try_into().unwrap()),
            vendor: u16::from_le_bytes([b[4], b[5]]),
            product: u16::from_le_bytes([b[6], b[7]]),
        };
    }
    len / 8
}

#[derive(Debug, PartialEq, Eq)]
pub struct Handle(u32);

impl Handle {
    pub fn claim(token: u32, buffer: &mut [u8; 520]) -> Option<Self> {
        let len = syscall4(
            SYS_AVM_GAMEPAD,
            1,
            token as u64,
            buffer.as_mut_ptr() as u64,
            520,
        );
        if !(9..=520).contains(&len) {
            return None;
        }
        buffer[6..8].copy_from_slice(&((len - 8) as u16).to_le_bytes());
        Some(Self(token))
    }
    pub fn token(&self) -> u32 {
        self.0
    }
    pub fn poll(&self, buf: &mut [u8; 64]) -> Option<usize> {
        let len = syscall4(
            SYS_AVM_GAMEPAD,
            2,
            self.0 as u64,
            buf.as_mut_ptr() as u64,
            64,
        );
        (len <= 64).then_some(len as usize)
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        syscall4(SYS_AVM_GAMEPAD, 3, self.0 as u64, 0, 0);
    }
}
