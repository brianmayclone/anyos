//! Glassy AQL resources shared by GC 10.3.6 and GC 11. The two guards
//! and the privileged MQD and GCVM tables are absent from shader mappings.
//! This module does not operate a hardware scheduler or touch any registers.
use super::{
    gfx11::{Region, Tables, Usage},
    interval, Adapter, Binding, PACKET_INVALID, WORKSPACE_SIZE,
};

pub(super) const PAGE: usize = 4096;
pub(super) const VA: u64 = 1 << 32;
pub(super) const SLOTS: u32 = 64;
pub(super) const COUNTERS: usize = PAGE;
pub(super) const EOP: usize = 2 * PAGE;
pub(super) const WORK: usize = 3 * PAGE;
pub(super) const PROGRAM: usize = WORK + WORKSPACE_SIZE + PAGE;
pub(super) const CODE_BYTES: usize = 3 * PAGE;
pub(super) const SCENE: usize = PROGRAM + CODE_BYTES + PAGE;
pub(super) const INPUT: usize = (libgpu_abi::glass::MAX_PIXELS * 4).next_multiple_of(PAGE);
pub(super) const MQD: usize = SCENE + INPUT;
pub(super) const ROOT: usize = MQD + PAGE;
pub const BYTES: usize = ROOT + 8 * PAGE;
const _: () = assert!(WORKSPACE_SIZE % PAGE == 0 && SLOTS as usize * 64 == PAGE);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Error {
    Device,
    Busy,
    Mapping,
    Tables,
    Readback,
    Timeout,
    Fault,
}

/// Immutable resource assignment from the owner of the PCI function.
#[derive(Clone, Copy)]
pub struct Resources {
    pub adapter: Adapter,
    pub cpu: usize,
    pub dma: u64,
    pub bytes: usize,
    /// Privileged mapping of the MQD page at offset MQD in this allocation.
    pub mqd_vm0: u64,
    pub bell_cpu: usize,
    pub bell_dword: u32,
}

pub const MQD_OFFSET: usize = MQD;

/// A 4 KiB aligned run in a private IOMMU aperture. Keep the two guard
/// pages unmapped in both the IOMMU and GCVM. Only queue data and the MQD
/// can receive device writes. Device page-table walks are read-only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub phys: u64,
    pub io: u64,
    pub bytes: usize,
    pub writable: bool,
}

pub fn runs(phys: u64, aperture: u64) -> Result<[Run; 5], Error> {
    if !interval(phys, BYTES, PAGE as u64) || !interval(aperture, BYTES, PAGE as u64) {
        return Err(Error::Mapping);
    }
    let map = |offset: usize, bytes, writable| Run {
        phys: phys + offset as u64,
        io: aperture + offset as u64,
        bytes,
        writable,
    };
    Ok([
        map(0, WORK + WORKSPACE_SIZE, true),
        map(PROGRAM, CODE_BYTES, false),
        map(SCENE, INPUT, false),
        map(MQD, PAGE, true),
        map(ROOT, BYTES - ROOT, false),
    ])
}

impl Resources {
    pub(super) fn layout(self, gfx: (u8, u8, u8)) -> Result<Binding, Error> {
        if self.cpu == 0
            || self.cpu % PAGE != 0
            || self.cpu.checked_add(BYTES).is_none()
            || self.bytes != BYTES
            || !interval(self.dma, BYTES, PAGE as u64)
            || !interval(self.mqd_vm0, PAGE, PAGE as u64)
            || self.bell_dword == 0
            || self.bell_dword >= 1 << 26
            || self.bell_dword & 1 != 0
            || self.bell_cpu.checked_add(8).is_none()
            || (self.cpu < self.bell_cpu + 8 && self.bell_cpu < self.cpu + BYTES)
        {
            return Err(Error::Mapping);
        }
        let b = Binding {
            adapter: self.adapter,
            gfx,
            ring: self.cpu,
            slots: SLOTS,
            producer: self.cpu + COUNTERS,
            consumer: self.cpu + COUNTERS + 64,
            workspace: self.cpu + WORK,
            workspace_va: VA + WORK as u64,
            bytes: WORKSPACE_SIZE,
            doorbell: self.bell_cpu,
        };
        b.valid().then_some(b).ok_or(Error::Mapping)
    }

    pub(super) fn tables(self) -> Result<Tables, Error> {
        let map = |offset: usize, len, usage| Region {
            va: VA + offset as u64,
            dma: self.dma + offset as u64,
            len,
            usage,
        };
        Tables::build(
            self.dma + ROOT as u64,
            BYTES - ROOT,
            &[
                map(0, WORK + WORKSPACE_SIZE, Usage::Coherent),
                map(PROGRAM, CODE_BYTES, Usage::Program),
                map(SCENE, INPUT, Usage::CoherentInput),
            ],
        )
        .ok_or(Error::Tables)
    }
}

/// CPU-only staging, shared by gpu=stage and the device loader. No
/// addresses are embedded until an isolated DMA domain has been obtained.
pub(super) fn stage_program(arena: &mut [u8], code: &[u8]) -> Result<(), Error> {
    if arena.len() != BYTES || code.is_empty() || code.len() > CODE_BYTES {
        return Err(Error::Mapping);
    }
    arena.fill(0);
    for slot in arena[..PAGE].chunks_exact_mut(64) {
        slot[..4].copy_from_slice(&PACKET_INVALID.to_le_bytes());
    }
    arena[PROGRAM..PROGRAM + code.len()].copy_from_slice(code);
    Ok(())
}

/// Initialize private data and privileged tables in one CPU-only operation.
pub(super) fn populate(
    arena: &mut [u8],
    code: &[u8],
    mqd: &[u32; 512],
    tables: &Tables,
) -> Result<(), Error> {
    // No partial contents on failure. Clear every counter, reserved word,
    // guard and previous command before installing this chip's program.
    stage_program(arena, code)?;
    for (dst, word) in arena[MQD..ROOT].chunks_exact_mut(4).zip(mqd) {
        dst.copy_from_slice(&word.to_le_bytes());
    }
    for (dst, word) in arena[ROOT..].chunks_exact_mut(8).zip(tables.image()) {
        dst.copy_from_slice(&word.to_le_bytes());
    }
    Ok(())
}
