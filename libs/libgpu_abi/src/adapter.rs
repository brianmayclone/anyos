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
/// For `PREFER` instead of a card: the one that shares the memory of the processor, or the faster one
pub const SAVING: u64 = 1;
pub const PERFORMANCE: u64 = 2;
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

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Kind {
    /// Shares the memory of the processor.
    Integrated,
    /// Of a virtual machine, or unknown.
    Other,
    /// Has memory of its own.
    Discrete,
}

/// Graphics inside AMD processors. They sit behind a bridge like a separate
/// card, so only the number tells them apart.
const AMD_INTEGRATED: [core::ops::RangeInclusive<u16>; 20] = [
    0x1304..=0x131d, // Kaveri
    0x13c0..=0x13c0, // Granite Ridge
    0x1506..=0x1506, // Mendocino
    0x150e..=0x150e, // Strix Point
    0x1586..=0x1586, // Strix Halo
    0x15bf..=0x15bf, // Phoenix
    0x15c8..=0x15c8, // Phoenix 2
    0x15d8..=0x15d8, // Picasso, Raven 2
    0x15dd..=0x15dd, // Raven
    0x15e7..=0x15e7, // Barcelo
    0x1114..=0x1114, // Krackan
    0x1636..=0x1636, // Renoir
    0x1638..=0x1638, // Cezanne
    0x163f..=0x163f, // Van Gogh
    0x164c..=0x164e, // Lucienne, Rembrandt, Raphael
    0x1681..=0x1681, // Rembrandt
    0x1900..=0x1901, // Hawk Point
    0x9830..=0x985f, // Kabini, Mullins
    0x9870..=0x9877, // Carrizo
    0x98e4..=0x98e4, // Stoney
];

/// Intel's own graphics are always on the first bus, its cards never.
pub fn kind(bdf: u16, vendor: u16, device: u16) -> Kind {
    match vendor {
        0x8086 if bdf >> 8 == 0 => Kind::Integrated,
        0x8086 | 0x10de => Kind::Discrete,
        0x1002 if bdf >> 8 == 0 || AMD_INTEGRATED.iter().any(|r| r.contains(&device)) => Kind::Integrated,
        0x1002 => Kind::Discrete,
        _ => Kind::Other,
    }
}

/// What a program finds here at its start counts for it and all it starts, instead of
/// the choice for all programs.
pub const PROGRAM_KEY: &str = "ANYOS_GRAPHICS";
/// The value for one of the two choices that a single program can have
pub fn program_word(wanted: u64) -> Option<&'static str> {
    match wanted {
        SAVING => Some("saving"),
        PERFORMANCE => Some("performance"),
        _ => None,
    }
}
/// The choices for single programs as the user's profile keeps them, a line for each:
/// the choice, a space and the path of the `.app`. Lines that say nothing are left out.
pub fn choices(text: &str) -> impl Iterator<Item = (u64, &str)> {
    text.lines().filter_map(|line| {
        let (wanted, path) = line.split_once(' ')?;
        let wanted = wanted.parse().ok().filter(|w| program_word(*w).is_some())?;
        path.starts_with('/').then_some((wanted, path))
    })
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
