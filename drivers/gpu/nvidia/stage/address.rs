//! Translate the complete cold-boot object graph into a dedicated contiguous
//! IOVA aperture. Physical frames need not be adjacent. No BAR or GOP address
//! is used as a VRAM offset. Preparing a layout never grants DMA ownership.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub phys: u64,
    pub io: u64,
    pub bytes: usize,
    pub writable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: u64,
    pub bytes: u64,
}

impl Span {
    fn end(self) -> Result<u64, Error> {
        if self.bytes == 0 {
            return Err(Error::Range);
        }
        self.start.checked_add(self.bytes).ok_or(Error::Range)
    }
}

/// Keep the entire upper 256 MiB unavailable to other users while ACR
/// determines WPR2. Inputs are authoritative local FB offsets from the
/// display owner, never CPU addresses relative to a presumed linear BAR1.
pub fn reserve(fb_mib: u32, minimum: u64, scanout: Span, other: &[Span]) -> Result<Span, Error> {
    let total = u64::from(fb_mib) * MIB;
    if !(257..=65536).contains(&fb_mib) || minimum == 0 || minimum > 256 * MIB {
        return Err(Error::Range);
    }
    let top = Span {
        start: total - 256 * MIB,
        bytes: 256 * MIB,
    };
    for span in core::iter::once(&scanout).chain(other) {
        if span.end()? > top.start {
            return Err(Error::Range);
        }
    }
    Ok(top)
}

pub struct Plan<P: Memory> {
    pub(crate) stage: Stage<P>,
    pub(crate) runs: Vec<Run>,
    pub(crate) extent: Span,
}

impl<P: Memory> Stage<P> {
    /// Consume the CPU-addressed staging image so the same descriptors can
    /// never be translated twice. All errors drop unpublished allocations.
    pub fn relocate(mut self, aperture: Span) -> Result<Plan<P>, Error> {
        let limit = aperture.end()?;
        if aperture.start == 0
            || (aperture.start | limit) & (PAGE as u64 - 1) != 0
            || limit > 1 << 47
        {
            return Err(Error::Dma);
        }
        let mut next = aperture.start;
        let mut runs = Vec::new();
        runs.try_reserve_exact(self.image.len() + 12)
            .map_err(|_| Error::Memory)?;
        let mut map = |p: &P, writable| -> Result<u64, Error> {
            let io = next;
            let bytes = p.bytes().len();
            next = next
                .checked_add(bytes as u64)
                .filter(|n| *n <= limit)
                .ok_or(Error::Dma)?;
            runs.push(Run {
                phys: p.addr(),
                io,
                bytes,
                writable,
            });
            Ok(io)
        };
        let mut image = Vec::new();
        image
            .try_reserve_exact(self.image.len())
            .map_err(|_| Error::Memory)?;
        for p in &self.image {
            image.push(map(p, false)?);
        }
        let root = map(&self.radix, false)?;
        let boot = map(&self.boot, false)?;
        let fmc = map(&self.fmc, false)?;
        let signature = map(&self.signature, false)?;
        let wpr = map(&self.wpr, true)?;
        let args = map(&self.fmc_args, false)?;
        let libos = map(&self.libos, false)?;
        let rm = map(&self.rm_args, false)?;
        let shared = map(&self.shared, true)?;
        for (i, p) in self.logs.iter_mut().enumerate() {
            let io = map(p, true)?;
            u64_at(self.libos.bytes_mut(), i * 32 + 8, io);
            write_ptes(p, 8, io);
        }
        write_ptes(&mut self.shared, 0, shared);
        u64_at(self.rm_args.bytes_mut(), 0, shared);
        u64_at(self.libos.bytes_mut(), 104, rm);
        for (off, io) in [(16, root), (32, boot), (72, signature)] {
            u64_at(self.wpr.bytes_mut(), off, io);
        }
        u64_at(self.fmc_args.bytes_mut(), 16, wpr);
        u64_at(self.fmc_args.bytes_mut(), 48, libos);
        u64_at(&mut self.cot, 12, fmc);
        u64_at(&mut self.cot, 860, args);

        // One root, one directory, then 512 little-endian PTEs per leaf.
        let table = self.radix.bytes_mut();
        let count: usize = self.image.iter().map(|p| p.bytes().len() / PAGE).sum();
        let leaves = count.div_ceil(PAGE / 8);
        if count == 0 || leaves > PAGE / 8 || table.len() != (leaves + 2) * PAGE {
            return Err(Error::Dma);
        }
        table.fill(0);
        u64_at(table, 0, root + PAGE as u64);
        for i in 0..leaves {
            u64_at(table, PAGE + 8 * i, root + ((2 + i) * PAGE) as u64);
        }
        let mut slot = 2 * PAGE;
        for (p, base) in self.image.iter().zip(image) {
            for i in (0..p.bytes().len()).step_by(PAGE) {
                u64_at(table, slot, base + i as u64);
                slot += 8;
            }
        }
        Ok(Plan {
            stage: self,
            runs,
            extent: Span {
                start: aperture.start,
                bytes: next - aperture.start,
            },
        })
    }
}
