//! An Ethernet port scoped to the calling thread, network namespace and
//! account. The kernel unregisters it automatically if the owner exits.
use core::marker::PhantomData;
use libsyscall::{syscall4, SYS_AVM_LAN};

#[derive(Debug, PartialEq, Eq)]
pub struct Port {
    id: u8,
    lan: u8,
    _owner: PhantomData<*mut ()>,
}
impl Port {
    pub fn open(lan: u8) -> Option<Self> {
        let id = syscall4(SYS_AVM_LAN, 0, lan as u64, 0, 0);
        if !(2..=254).contains(&id) {
            return None;
        }
        Some(Self {
            id: id as u8,
            lan,
            _owner: PhantomData,
        })
    }
    pub fn mac(&self) -> [u8; 6] {
        [2, 0x41, 0x56, 0x4d, self.lan, self.id]
    }
    pub fn send(&self, frame: &[u8]) -> bool {
        syscall4(
            SYS_AVM_LAN,
            2,
            self.id as u64,
            frame.as_ptr() as u64,
            frame.len() as u64,
        ) == frame.len() as u64
    }
    pub fn receive(&self, frame: &mut [u8; 1518]) -> usize {
        let n = syscall4(
            SYS_AVM_LAN,
            3,
            self.id as u64,
            frame.as_mut_ptr() as u64,
            1518,
        );
        if n > 1518 {
            0
        } else {
            n as usize
        }
    }
}
impl Drop for Port {
    fn drop(&mut self) {
        syscall4(SYS_AVM_LAN, 1, self.id as u64, 0, 0);
    }
}
