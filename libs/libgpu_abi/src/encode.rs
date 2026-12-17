//! Pointer-free video syscall control words, shared by kernel and clients.
//! The kernel receives XRGB pixels, never a firmware job or GPU address.
use super::video::{Caps, VERSION};

pub const QUERY: u32 = 0;
/// Reserved QUERY selector for a completed RAM-only firmware test. Two
/// little-endian status masks (AMD, NVIDIA), never a synthetic PCI adapter.
pub const STAGE_REPORT: u32 = u32::MAX;
pub const STAGE_BYTES: usize = 8;
pub const OPEN: u32 = 1;
pub const SUBMIT: u32 = 2;
pub const CLOSE: u32 = 3;
pub const INFO_BYTES: usize = 32;
pub const MAX_ADAPTERS: u32 = 16;
pub const MAX_SESSIONS: usize = 4;
/// Independent boot diagnostics. Only caps.flags advertises a working encoder.
pub const CHIP_OK: u32 = 1;
pub const IMAGE_OK: u32 = 2;
pub const DMA_STAGED: u32 = 1 << 2;
pub const PSP_READY: u32 = 1 << 3;
pub const VCPU_READY: u32 = 1 << 4;
pub const FSP_READY: u32 = 1 << 5;
pub const GSP_READY: u32 = 1 << 6;
pub const TIMEOUT: u32 = 1 << 7;
pub const FAULT: u32 = 1 << 8;
pub const QUARANTINED: u32 = 1 << 9;
pub const FIRMWARE_MISSING: u32 = 1 << 10;
pub const ALLOC_FAILED: u32 = 1 << 11;
pub const IN_USE: u32 = 1 << 12;
pub const UNSUPPORTED: u32 = 1 << 13;
pub const INIT_REQUESTED: u32 = 1 << 14;
pub const MMIO_UNAVAILABLE: u32 = 1 << 15;
pub const CHECK_MASK: u32 = (1 << 16) - 1;
pub const BACKEND_NONE: u32 = 0;
pub const BACKEND_VCN: u32 = 1;
pub const BACKEND_NVENC: u32 = 2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Info {
    /// vendor | device << 16
    pub pci_id: u32,
    /// bus, slot, function and revision in little-endian order
    pub location: u32,
    pub backend: u32,
    /// All zeroes until a live queue passes an encode probe.
    pub caps: Caps,
    pub checks: u32,
}

impl Info {
    pub fn bytes(self) -> [u8; INFO_BYTES] {
        let words = [
            VERSION,
            self.pci_id,
            self.location,
            self.backend,
            self.caps.flags,
            self.caps.max_width,
            self.caps.max_height,
            self.checks,
        ];
        let mut bytes = [0; INFO_BYTES];
        for (dst, src) in bytes.chunks_exact_mut(4).zip(words) {
            dst.copy_from_slice(&src.to_le_bytes());
        }
        bytes
    }

    pub fn from_bytes(bytes: &[u8; INFO_BYTES]) -> Option<Self> {
        let mut words = [0; 8];
        for (dst, src) in words.iter_mut().zip(bytes.chunks_exact(4)) {
            *dst = u32::from_le_bytes(src.try_into().ok()?);
        }
        let [version, pci_id, location, backend, flags, max_width, max_height, checks] = words;
        (version == VERSION && checks & !CHECK_MASK == 0).then_some(Self {
            pci_id,
            location,
            backend,
            checks,
            caps: Caps {
                flags,
                max_width,
                max_height,
            },
        })
    }
}

/// Fixed-size, progressive AVC 4:2:0 frames, aligned to full macroblocks.
/// Bounds match the portable encoder and limit the cost per live stream.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Shape {
    pub width: u16,
    pub height: u16,
}

impl Shape {
    pub fn new(width: u32, height: u32) -> Option<Self> {
        if width == 0
            || height == 0
            || width > 4096
            || height > 4096
            || width % 16 != 0
            || height % 16 != 0
            || width * height > 4096 * 2160
        {
            return None;
        }
        Some(Self {
            width: width as u16,
            height: height as u16,
        })
    }
    pub fn pixels(self) -> usize {
        self.width as usize * self.height as usize
    }
    pub fn max_packet(self) -> usize {
        self.pixels() / 256 * 416 + 4096
    }
}
