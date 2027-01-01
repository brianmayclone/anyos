//! PCI adapter inventory and process-local renderer selection (syscall 513).
pub const QUERY: u32 = 8;
pub const SELECT: u32 = 9;
pub const AUTO: u32 = 0x10000;
pub const DISPLAY: u32 = 1;
pub const RENDER: u32 = 2;
pub const HAS_3D: u32 = 4;
pub const ISOLATED: u32 = 8;
pub const PINNED: u32 = 16;
/// The driver crashed or the card no longer answers.
pub const FAILED: u32 = 32;
/// Shares the memory of the processor.
pub const INTEGRATED: u32 = 64;
/// The card that the user has chosen, see `PREFER`.
pub const PREFERRED: u32 = 128;
/// The driver of its maker runs it and has passed its test. Then `driver` is the
/// name of the card, and `submissions` is the work that the card has reported as done.
pub const MAKER: u32 = 256;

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

/// The user's card for programs that start to draw, `pack`ed, or zero for the
/// automatic choice. Only the compositor may set it.
pub const PREFER: u32 = 12;
const CHOSEN: u64 = 1 << 63;

pub const fn pack(bdf: u16, vendor: u16, device: u16) -> u64 {
    CHOSEN | (device as u64) << 32 | (vendor as u64) << 16 | bdf as u64
}
/// Address, vendor and device
pub const fn unpack(wanted: u64) -> Option<(u16, u16, u16)> {
    if wanted & CHOSEN == 0 {
        return None;
    }
    Some((wanted as u16, (wanted >> 16) as u16, (wanted >> 32) as u16))
}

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
