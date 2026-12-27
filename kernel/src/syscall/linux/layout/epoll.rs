//! Linux UAPI eventpoll.h packs epoll_event only on x86-64.
//! The data field is an opaque 64-bit cookie, even for an fd registration.

pub const SIZE: usize = 16;
pub const X86_64_SIZE: usize = 12;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct EpollEvent {
    pub events: u32,
    pad: u32,
    pub data: u64,
}

const _: () = {
    assert!(core::mem::size_of::<EpollEvent>() == SIZE);
    assert!(core::mem::align_of::<EpollEvent>() == 8);
    assert!(core::mem::offset_of!(EpollEvent, events) == 0);
    assert!(core::mem::offset_of!(EpollEvent, data) == 8);
};

impl EpollEvent {
    pub const fn new(events: u32, data: u64) -> Self {
        Self { events, pad: 0, data }
    }

    pub fn from_bytes(bytes: &[u8; SIZE]) -> Self {
        Self::new(
            u32::from_le_bytes(bytes[..4].try_into().unwrap()),
            u64::from_le_bytes(bytes[8..].try_into().unwrap()),
        )
    }

    pub fn to_bytes(self) -> [u8; SIZE] {
        let mut bytes = [0; SIZE];
        bytes[..4].copy_from_slice(&self.events.to_le_bytes());
        bytes[8..].copy_from_slice(&self.data.to_le_bytes());
        bytes
    }

    pub fn from_x86_64(bytes: &[u8; X86_64_SIZE]) -> Self {
        Self::new(
            u32::from_le_bytes(bytes[..4].try_into().unwrap()),
            u64::from_le_bytes(bytes[4..].try_into().unwrap()),
        )
    }

    pub fn to_x86_64(self) -> [u8; X86_64_SIZE] {
        let mut bytes = [0; X86_64_SIZE];
        bytes[..4].copy_from_slice(&self.events.to_le_bytes());
        bytes[4..].copy_from_slice(&self.data.to_le_bytes());
        bytes
    }
}

#[cfg(test)]
#[test]
fn packed_cookie_and_dirty_input_padding() {
    let packed = [1, 0, 0, 128, 1, 2, 3, 4, 5, 6, 7, 255];
    let event = EpollEvent::from_x86_64(&packed);
    assert_eq!(event.events, 0x80000001);
    assert_eq!(event.data, 0xff07060504030201);
    let mut arm = event.to_bytes();
    assert_eq!(&arm[4..8], &[0; 4]);
    assert_eq!(&arm[8..], &packed[4..]);
    arm[4..8].fill(0xff);
    assert_eq!(EpollEvent::from_bytes(&arm).to_x86_64(), packed);
    assert_eq!(EpollEvent::from_bytes(&arm), event);
}
