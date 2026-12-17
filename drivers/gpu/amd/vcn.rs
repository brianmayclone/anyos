//! Low-delay H.264 encoding on a dedicated AMD VCN 3.1.2 encode queue.
//!
//! The device owner provides one isolated, coherent allocation and an
//! already initialized queue. This module owns the physical packet format,
//! RGB conversion request, reference state, fence and feedback validation.
//! It never treats GOP, a PCI ID, or a compute queue as a video engine.
#[path = "vcn/avc.rs"]
mod avc;
#[path = "vcn/bootstrap.rs"]
pub mod bootstrap;
#[path = "vcn/commands.rs"]
mod commands;
#[path = "vcn/discovery.rs"]
pub mod discovery;
#[path = "vcn/firmware.rs"]
pub mod firmware;
#[path = "vcn/ring.rs"]
pub mod ring;
#[path = "vcn/smu.rs"]
pub mod smu;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Unsupported,
    Dimensions,
    Buffer,
    Queue,
    Timeout,
    Feedback,
    Closed,
}

/// Only identifies an implemented packet layout. A live queue must also
/// supply matching IP discovery, firmware, physical mappings and fences.
pub const fn supports(device: u16) -> bool {
    device == 0x13c0
}

#[derive(Clone, Copy)]
pub struct Device {
    pub device: u16,
    /// IP discovery version, major/minor/revision. Not the family alias.
    pub ip: (u8, u8, u8),
    /// Full VCN microcode version from the firmware header.
    pub firmware: u32,
}

fn compatible_interface(firmware: u32) -> bool {
    (firmware >> 20) & 15 == 1 && (firmware >> 12) & 255 >= 30
}

impl Device {
    fn compatible(self) -> bool {
        supports(self.device) && self.ip == (3, 1, 2) && compatible_interface(self.firmware)
    }
}

/// A dedicated queue on one local adapter. The IB must be copied into
/// private pinned memory before submission. Never share rings, VMIDs,
/// feedback pages or workspaces with another client.
///
/// # Safety
/// The owner has checked PCI vendor 1002, IP discovery and harvest mask,
/// booted signed VCN firmware, established the client's GPU address space
/// and pinned and invalidated all mappings. bind returns one new contiguous
/// range of GPU virtual addresses. CPU access via memory() and device
/// access are exclusive. submit publishes CPU writes, wait synchronizes
/// device writes back. On any failure quarantine must stop DMA or retain
/// all allocations until reset. Drop must not free in-flight resources.
pub unsafe trait Queue: Send {
    fn device(&self) -> Device;
    fn bind(&mut self, bytes: usize) -> Result<u64, Error>;
    fn memory(&mut self) -> &mut [u8];
    /// # Safety
    /// The IB must contain only validated driver commands addressing this binding.
    unsafe fn submit(&mut self, words: &[u32], sequence: u32) -> Result<(), Error>;
    fn wait(&mut self, sequence: u32, timeout_us: u32) -> Result<(), Error>;
    fn quarantine(&mut self);
}

#[derive(Clone, Copy)]
struct Layout {
    width: u32,
    height: u32,
    pitch: u32,
    rec_y: u32,
    input: usize,
    dpb: usize,
    stream: usize,
    capacity: usize,
    size: usize,
}

const FEEDBACK: usize = 128 * 1024;
const PAGE: usize = 4096;

impl Layout {
    fn new(width: u16, height: u16) -> Result<Self, Error> {
        if !(128..=4096).contains(&width)
            || !(128..=2160).contains(&height)
            || (width | height) % 16 != 0
        {
            return Err(Error::Dimensions);
        }
        let (width, height) = (u32::from(width), u32::from(height));
        let pitch = width.next_multiple_of(256);
        let rec_y = pitch * height.max(256);
        let input = FEEDBACK + PAGE;
        // EFC reads one linear XRGB surface. Keep two reconstructions,
        // each with its own 8-bit luma and interleaved chroma planes.
        let dpb = input + (pitch * height * 4) as usize;
        let stream = dpb + (rec_y * 3) as usize;
        let capacity = ((width * height / 256) as usize * 416 + PAGE).next_multiple_of(PAGE);
        Ok(Self {
            width,
            height,
            pitch,
            rec_y,
            input,
            dpb,
            stream,
            capacity,
            size: stream + capacity,
        })
    }
    fn level(self) -> u32 {
        if self.width <= 2048 && self.height <= 1088 && self.width * self.height <= 8704 * 256 {
            42
        } else {
            52
        }
    }
}

pub struct Encoder<Q: Queue> {
    queue: Q,
    layout: Layout,
    base: u64,
    task: u32,
    frame: u8,
    idr_id: u8,
    open: bool,
}

impl<Q: Queue> Encoder<Q> {
    pub fn new(mut queue: Q, width: u16, height: u16) -> Result<Self, Error> {
        if !queue.device().compatible() {
            return Err(Error::Unsupported);
        }
        let layout = Layout::new(width, height)?;
        let base = queue.bind(layout.size)?;
        if base == 0
            || base % PAGE as u64 != 0
            || !base
                .checked_add(layout.size as u64)
                .is_some_and(|end| end <= (1 << 47))
        {
            return Err(Error::Buffer);
        }
        queue
            .memory()
            .get_mut(..layout.size)
            .ok_or(Error::Buffer)?
            .fill(0);
        let mut enc = Self {
            queue,
            layout,
            base,
            task: 0,
            frame: 0,
            idr_id: 0,
            open: true,
        };
        enc.run(commands::Job::Start)?;
        Ok(enc)
    }

    fn fail(&mut self, error: Error) -> Error {
        self.open = false;
        self.queue.quarantine();
        error
    }

    fn run(&mut self, job: commands::Job) -> Result<(), Error> {
        if !self.open {
            return Err(Error::Closed);
        }
        let Some(seq) = self.task.checked_add(1) else {
            return Err(self.fail(Error::Queue));
        };
        let ib = commands::build(self.layout, self.base, seq, job);
        // SAFETY: the driver builds every command from the checked layout.
        let result = unsafe { self.queue.submit(ib.words(), seq) }
            .and_then(|_| self.queue.wait(seq, 500_000));
        if let Err(e) = result {
            return Err(self.fail(e));
        }
        self.task = seq;
        Ok(())
    }

    /// The caller pads the source to the coded size. Stride is in pixels.
    /// Full-range RGB -> BT.709 4:2:0 is performed by VCN's input converter.
    pub fn encode(
        &mut self,
        pixels: &[u32],
        stride: usize,
        force_idr: bool,
        out: &mut [u8],
    ) -> Result<usize, Error> {
        if !self.open {
            return Err(Error::Closed);
        }
        let l = self.layout;
        let (w, h) = (l.width as usize, l.height as usize);
        if stride < w
            || !(h - 1)
                .checked_mul(stride)
                .and_then(|n| n.checked_add(w))
                .is_some_and(|n| n <= pixels.len())
        {
            return Err(Error::Buffer);
        }
        let index = if force_idr || self.frame >= 120 {
            0
        } else {
            self.frame
        };
        let prefix = if index == 0 { avc::headers(l, out)? } else { 0 };
        {
            let buffer = self.queue.memory().get_mut(..l.size).ok_or(Error::Buffer)?;
            buffer[FEEDBACK..FEEDBACK + PAGE].fill(0);
            let dst = &mut buffer[l.input..l.dpb];
            for (row, src) in dst
                .chunks_exact_mut(l.pitch as usize * 4)
                .zip(pixels.chunks(stride))
            {
                // All supported targets are little endian. Do not copy
                // application stride padding into the GPU allocation.
                for (p, word) in row.chunks_exact_mut(4).zip(&src[..w]) {
                    p.copy_from_slice(&word.to_le_bytes());
                }
            }
        }
        self.run(commands::Job::Frame {
            index,
            idr_id: self.idr_id,
        })?;
        let data = self.queue.memory();
        let Some(bytes) = feedback(data, l, self.task, index == 0) else {
            return Err(self.fail(Error::Feedback));
        };
        let n = prefix + bytes.len();
        if n > out.len() {
            // The encoder advanced its reference but the client did not.
            // Re-establish a clean reference on the next call.
            self.frame = 0;
            return Err(Error::Buffer);
        }
        out[prefix..n].copy_from_slice(bytes);
        if index == 0 {
            self.idr_id ^= 1;
        }
        self.frame = index + 1;
        Ok(n)
    }

    pub fn close(&mut self) -> Result<(), Error> {
        if self.open {
            self.run(commands::Job::Close)?;
            self.open = false;
        }
        Ok(())
    }
}

impl<Q: Queue> Drop for Encoder<Q> {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

fn feedback(data: &[u8], l: Layout, seq: u32, idr: bool) -> Option<&[u8]> {
    let fb = data.get(FEEDBACK..FEEDBACK + 40)?;
    let word = |i: usize| u32::from_le_bytes(fb[i * 4..i * 4 + 4].try_into().unwrap()) as usize;
    // VCN pads the end of the bitstream. Word 8 reduces its size,
    // the first byte stays at the STREAM packet's offset (always 0).
    let n = word(6).checked_sub(word(8))?;
    if word(0) != seq as usize || word(1) != 1 || n == 0 || word(6) > l.capacity {
        return None;
    }
    let bytes = data.get(l.stream..l.stream + n)?;
    let slice = bytes
        .strip_prefix(&[0, 0, 0, 1])
        .or_else(|| bytes.strip_prefix(&[0, 0, 1]))?;
    // Require the same reference flags and NAL type as the VCN template.
    if slice.len() < 2 || slice[0] != if idr { 0x65 } else { 0x41 } {
        return None;
    }
    Some(bytes)
}
