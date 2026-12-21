//! PCI adapter inventory and process-local renderer selection (syscall 513).
pub const QUERY: u32 = 8;
pub const SELECT: u32 = 9;
pub const AUTO: u32 = 0x10000;
pub const DISPLAY: u32 = 1;
pub const RENDER: u32 = 2;
pub const HAS_3D: u32 = 4;
pub const ISOLATED: u32 = 8;
pub const PINNED: u32 = 16;

#[derive(Default, Debug, Clone, Copy)]
#[repr(C)]
pub struct AdapterInfo {
    /// PCI domain 0, bus:device.function packed as 8:5.3 bits.
    pub bdf: u16,
    pub vendor: u16,
    pub device: u16,
    pub revision: u8,
    pub subclass: u8,
    pub flags: u32,
    pub driver: [u8; 32],
}
const _: () = assert!(core::mem::size_of::<AdapterInfo>() == 44);
