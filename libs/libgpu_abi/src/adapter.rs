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

pub const STATS: u32 = 10;
/// Static diagnostic text for the Intel boot display (00:02.0).
pub const INTEL_FALLBACK: u32 = 11;
pub const UNKNOWN: u64 = u64::MAX;

/// Snapshot for one PCI function. Only actual hardware sampling may supply
/// percentages (0..=100). Completed requests and transferred payload bytes
/// are cumulative driver counters, never a proxy for engine utilization.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Stats {
    pub version: [u8; 24],
    pub graphics_pct: u64,
    pub memory_pct: u64,
    pub encode_pct: u64,
    pub decode_pct: u64,
    pub vram_total: u64,
    pub vram_used: u64,
    /// Guest RAM backing scanouts and transfer buffers (not device VRAM).
    pub shared_buffers: u64,
    pub submissions: u64,
    pub transfer_bytes: u64,
}
const _: () = assert!(core::mem::size_of::<Stats>() == 96);
impl Default for Stats {
    fn default() -> Self {
        Self {
            version: [0; 24],
            graphics_pct: UNKNOWN,
            memory_pct: UNKNOWN,
            encode_pct: UNKNOWN,
            decode_pct: UNKNOWN,
            vram_total: UNKNOWN,
            vram_used: UNKNOWN,
            shared_buffers: UNKNOWN,
            submissions: UNKNOWN,
            transfer_bytes: UNKNOWN,
        }
    }
}
