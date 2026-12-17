//! Low-delay H.264 Annex B access units for the anyOS desktop.
//! The coded region is aligned to 16. The transport crops to the visible
//! image. All native providers are synchronous and process-local.
#![no_std]
extern crate alloc;

#[cfg(target_os = "none")]
pub mod anyos;
mod baseline;
mod hardware;

use alloc::vec::Vec;
pub use hardware::register;
pub use libgpu_abi::video::{Caps, Provider};

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Error {
    InvalidSize,
    InvalidFrame,
    NoMemory,
    Unsupported,
    Device,
    Bitstream,
}

type Result<T> = core::result::Result<T, Error>;

#[derive(Clone, Copy)]
struct Size {
    w: usize,
    h: usize,
    coded_w: usize,
    coded_h: usize,
}

impl Size {
    fn new(width: u16, height: u16) -> Result<Self> {
        let (w, h) = (width as usize, height as usize);
        if w == 0 || h == 0 || w > 4096 || h > 4096 {
            return Err(Error::InvalidSize);
        }
        let (coded_w, coded_h) = (w.next_multiple_of(16), h.next_multiple_of(16));
        if coded_w * coded_h > 4096 * 2160 {
            return Err(Error::InvalidSize);
        }
        Ok(Self {
            w,
            h,
            coded_w,
            coded_h,
        })
    }

    fn blocks(self) -> usize {
        self.coded_w * self.coded_h / 256
    }
}

enum Backend {
    Cpu(baseline::Baseline),
    Device(hardware::Device),
}

pub struct Encoder {
    size: Size,
    backend: Backend,
    output: Vec<u8>,
    idr: bool,
    need_idr: bool,
}

impl Encoder {
    /// Query the registered device. Opening the intended mode is still
    /// required, since the current session budget can change at any time.
    pub fn hardware_caps() -> Result<Caps> {
        hardware::Device::probe().map(|(_, caps)| caps)
    }

    /// Prefer hardware. A device error after the stream starts is terminal
    /// for the current picture sequence. The caller chooses recovery.
    pub fn new(width: u16, height: u16) -> Result<Self> {
        match Self::hardware(width, height) {
            Err(Error::Unsupported | Error::Device) => Self::software(width, height),
            result => result,
        }
    }

    pub fn hardware(width: u16, height: u16) -> Result<Self> {
        let size = Size::new(width, height)?;
        Self::init(size, Backend::Device(hardware::Device::open(size)?))
    }

    pub fn software(width: u16, height: u16) -> Result<Self> {
        let size = Size::new(width, height)?;
        Self::init(size, Backend::Cpu(baseline::Baseline::new(size)?))
    }

    fn init(size: Size, backend: Backend) -> Result<Self> {
        let mut output = Vec::new();
        // I_PCM is 384 bytes per macroblock. Full-range samples may
        // expand by half for emulation prevention. Reserve space for skip codes, MB
        // headers, parameter sets and hardware codec overhead.
        output
            .try_reserve_exact(size.blocks() * 592 + 4096)
            .map_err(|_| Error::NoMemory)?;
        Ok(Self {
            size,
            backend,
            output,
            idr: false,
            need_idr: true,
        })
    }

    pub fn is_hardware(&self) -> bool {
        matches!(self.backend, Backend::Device(_))
    }
    pub fn is_idr(&self) -> bool {
        self.idr
    }
    pub fn qp(&self) -> u8 {
        26
    }
    pub fn coded_size(&self) -> (u16, u16) {
        (self.size.coded_w as u16, self.size.coded_h as u16)
    }

    /// One display-order picture. Pixels are 0xXXRRGGBB, stride in pixels.
    /// The returned access unit remains valid until the next mutable borrow.
    pub fn encode(&mut self, pixels: &[u32], stride: usize, force_idr: bool) -> Result<&[u8]> {
        self.encode_against(pixels, &[], stride, force_idr)
    }

    /// Optional optimization for capture loops that already retain the last
    /// successfully encoded XRGB image. Supply it with the same stride or
    /// pass an empty slice. Key frames never rely on the previous picture.
    pub fn encode_against(
        &mut self,
        pixels: &[u32],
        previous: &[u32],
        stride: usize,
        force_idr: bool,
    ) -> Result<&[u8]> {
        let s = self.size;
        let key = self.need_idr || force_idr;
        if stride < s.w
            || (s.h - 1)
                .checked_mul(stride)
                .and_then(|v| v.checked_add(s.w))
                .is_none_or(|end| {
                    end > pixels.len() || (!key && !previous.is_empty() && end > previous.len())
                })
        {
            return Err(Error::InvalidFrame);
        }
        self.output.clear();
        self.need_idr = true;
        self.idr = match &mut self.backend {
            Backend::Cpu(enc) => {
                enc.encode(s, pixels, previous, stride, key, &mut self.output);
                key
            }
            Backend::Device(enc) => enc.encode(s, pixels, stride, key, &mut self.output)?,
        };
        self.need_idr = false;
        Ok(&self.output)
    }
}
