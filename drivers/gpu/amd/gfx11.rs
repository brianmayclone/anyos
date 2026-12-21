//! Offline GFX11 initialization. Build descriptors in ordinary memory before
//! the device manager binds a VM or loads a queue. No register or DMA access.
use super::{interval, Binding, WORKSPACE_SIZE};
use alloc::vec::Vec;
pub(crate) mod firmware;
pub(crate) mod mes;

/// RS64 ME, PFP and MEC each use the v2.0 GFX firmware envelope. The device
/// manager must select the correct image for each IP block and have the PSP
/// authenticate it. A CRC only detects accidental changes.
pub struct Rs64<'a> {
    pub version: u32,
    pub feature: u32,
    pub entry: u64,
    pub instructions: &'a [u8],
    pub data: &'a [u8],
}

impl<'a> Rs64<'a> {
    pub fn parse(image: &'a [u8]) -> Option<Self> {
        if !(256..=4 * 1024 * 1024).contains(&image.len()) {
            return None;
        }
        let word = |n: usize| u32::from_le_bytes(image[n * 4..n * 4 + 4].try_into().unwrap());
        // Common header, then gfx_firmware_header_v2_0. The CRC in the
        // gc_11_0_0 images covers everything after the common 32 bytes.
        if word(0) as usize != image.len()
            || word(1) != 60
            || word(2) != 2
            || word(3) != 11
            || word(4) == 0
            || word(5) as usize != image.len() - 256
            || word(6) != 256
            || word(10) != 256
        {
            return None;
        }
        let code = word(9) as usize;
        let data = word(11) as usize;
        let split = word(12) as usize;
        let entry = word(13) as u64 | (word(14) as u64) << 32;
        if code == 0
            || data == 0
            || code & 3 != 0
            || data & 3 != 0
            || entry & 3 != 0
            || split != code.checked_add(256)?
            || split.checked_add(data)? != image.len()
        {
            return None;
        }
        if !valid_crc(image, word(7)) {
            return None;
        }
        Some(Self {
            version: word(4),
            feature: word(8),
            entry,
            instructions: &image[256..split],
            data: &image[split..],
        })
    }
}

const PAGE: usize = 4096;
const WORDS: usize = PAGE / 8;
const DMA_MASK: u64 = 0x0000_ffff_ffff_f000;
const TABLE_FLAGS: u64 = 7; // valid, system, snooped
const READ: u64 = 1 << 5;
const WRITE: u64 = 1 << 6;
const EXEC: u64 = 1 << 4;
const UNCACHED: u64 = 3 << 48; // NV10 and GFX11 MTYPE_UC

#[derive(Clone, Copy)]
pub enum Usage {
    Program,
    Weights,
    /// A CPU-updated immutable input during each dispatch.
    CoherentInput,
    Coherent,
}

/// A run of pinned system pages, contiguous in the IOMMU's DMA space.
/// dma is a device-visible IOVA, never a kernel or process pointer.
#[derive(Clone, Copy)]
pub struct Region {
    pub va: u64,
    pub dma: u64,
    pub len: usize,
    pub usage: Usage,
}

/// GCVM depth 3, 512 entries per table, 4 KiB pages, translation-further
/// disabled. The root and descendants occupy the same contiguous DMA span.
/// Build in staging memory and install only on an inactive hardware context.
pub struct Tables {
    base: u64,
    words: Vec<u64>,
}

fn overlap(a: u64, len: usize, b: u64, bytes: usize) -> bool {
    a < b + bytes as u64 && b < a + len as u64
}

impl Tables {
    pub fn build(table_dma: u64, capacity: usize, regions: &[Region]) -> Option<Self> {
        if capacity % PAGE != 0
            || capacity < 4 * PAGE
            || capacity > 16 * 1024 * 1024
            || !interval(table_dma, capacity, PAGE as u64)
            || regions.is_empty()
            || regions.len() > 4096
        {
            return None;
        }
        let mut tables = Self {
            base: table_dma,
            words: Vec::new(),
        };
        tables.add_table(capacity)?;
        // Reject conflicting VAs and all DMA aliases, including executable
        // aliases of weights and any mapping of the table allocation itself.
        for (i, &r) in regions.iter().enumerate() {
            if r.len == 0
                || r.len % PAGE != 0
                || !interval(r.va, r.len, PAGE as u64)
                || !interval(r.dma, r.len, PAGE as u64)
                || overlap(r.dma, r.len, table_dma, capacity)
                || regions[..i].iter().any(|o| {
                    overlap(r.dma, r.len, o.dma, o.len) || overlap(r.va, r.len, o.va, o.len)
                })
            {
                return None;
            }
            let flags = TABLE_FLAGS
                | READ
                | match r.usage {
                    Usage::Program => EXEC,
                    Usage::Weights => 0,
                    Usage::CoherentInput => UNCACHED,
                    Usage::Coherent => WRITE | UNCACHED,
                };
            for offset in (0..r.len).step_by(PAGE) {
                let va = r.va + offset as u64;
                let mut first = 0;
                for shift in [39, 30, 21] {
                    let i = first + ((va >> shift) & 511) as usize;
                    if tables.words[i] == 0 {
                        let address = tables.add_table(capacity)?;
                        tables.words[i] = address | TABLE_FLAGS;
                    }
                    first = tables.first_index(tables.words[i]);
                }
                let index = first + ((va >> 12) & 511) as usize;
                tables.words[index] = (r.dma + offset as u64) | flags;
            }
        }
        Some(tables)
    }

    fn add_table(&mut self, capacity: usize) -> Option<u64> {
        let start = self.words.len() * 8;
        if start + PAGE > capacity {
            return None;
        }
        self.words.try_reserve(WORDS).ok()?;
        self.words.resize(self.words.len() + WORDS, 0);
        Some(self.base + start as u64)
    }

    fn first_index(&self, word: u64) -> usize {
        (((word & DMA_MASK) - self.base) / 8) as usize
    }

    pub fn root(&self) -> u64 {
        self.base | TABLE_FLAGS
    }
    pub fn image(&self) -> &[u64] {
        &self.words
    }
    pub fn pte(&self, va: u64) -> Option<u64> {
        if va >= 1 << 47 {
            return None;
        }
        let mut first = 0;
        for shift in [39, 30, 21] {
            let item = self.words[first + ((va >> shift) & 511) as usize];
            if item & 1 == 0 {
                return None;
            }
            first = self.first_index(item);
        }
        let pte = self.words[first + ((va >> 12) & 511) as usize];
        (pte & 1 != 0).then_some(pte)
    }
    fn coherent(&self, va: u64, len: usize) -> bool {
        let start = va & !(PAGE as u64 - 1);
        (start..va + len as u64).step_by(PAGE).all(|p| {
            self.pte(p)
                .is_some_and(|entry| entry & !DMA_MASK == TABLE_FLAGS | UNCACHED | READ | WRITE)
        })
    }
}

/// Non-preemptive, exclusive AQL queue placement. The MQD itself resides
/// in privileged VM0. All other addresses belong to the isolated queue VM.
#[derive(Clone, Copy)]
pub struct Placement {
    pub mqd_vm0: u64,
    pub ring: u64,
    pub read_index: u64,
    pub write_index: u64,
    pub eop: u64,
    pub doorbell_dword: u32,
    pub vmid: u8,
    /// Set only if PCIe atomics were negotiated and MEC supports the flag.
    pub atomics_ack: bool,
}

impl Placement {
    /// Build v11_compute_mqd with CP_HQD_ACTIVE and DOORBELL_EN clear.
    /// The caller reserves the VMID, pins the pages, enables hardware fault
    /// handling, flushes the TLB, and does the actual MQD load separately.
    pub(crate) fn descriptor(
        self,
        b: Binding,
        tables: &Tables,
        device: &super::radeon::Inventory,
    ) -> Option<[u32; 512]> {
        if !b.valid()
            || b.gfx.0 != 11
            || !device.matches(b)
            || !(8..=15).contains(&self.vmid)
            || !interval(self.mqd_vm0, 2048, 256)
            || self.doorbell_dword & 1 != 0
            || self.doorbell_dword >= 1 << 26
        {
            return None;
        }
        let ranges = [
            (self.ring, b.slots as usize * 64, 4096),
            (self.read_index, 8, 8),
            (self.write_index, 8, 8),
            (self.eop, 4096, 4096),
            (b.workspace_va, WORKSPACE_SIZE, 4096),
        ];
        for (i, &(va, n, align)) in ranges.iter().enumerate() {
            if !interval(va, n, align)
                || !tables.coherent(va, n)
                || ranges[..i]
                    .iter()
                    .any(|&(base, len, _)| overlap(va, n, base, len))
            {
                return None;
            }
        }
        let mut m = [0u32; 512];
        m[0] = 0xc0310800; // compute MQD header
        m[11] = 1;
        for offset in [23, 24, 26, 27, 44, 45, 46, 47] {
            m[offset] = u32::MAX;
        }
        for (offset, addr) in [
            (128, self.mqd_vm0),
            (136, self.ring >> 8),
            (139, self.read_index),
            (141, self.write_index),
            (165, self.eop >> 8),
        ] {
            m[offset] = addr as u32;
            m[offset + 1] = (addr >> 32) as u32;
        }
        m[131] = self.vmid as u32;
        m[132] = 1 | (0x55 << 8); // preload, no CWSR
        m[135] = 1 | (1 << 4) | (1 << 8); // enabled quantum
        m[143] = (self.doorbell_dword << 2) | (1 << 1);
        // RPTR block size, slot-based WPTR, full check, no RPTR update,
        // unordered dispatch. PQ size uses log2(dwords)-1.
        m[145] =
            (b.slots * 16).ilog2() - 1 | (5 << 8) | (1 << 14) | (2 << 18) | (1 << 27) | (1 << 28);
        m[149] = 3 << 20;
        m[160] = (1 << 14) | ((self.atomics_ack as u32) << 29);
        m[162] = 1 << 8;
        m[167] = 9; // EOP = log2(4096 bytes / 4) - 1
        m[181] = 1; // AQL control
        Some(m)
    }
}

/// Populate an unpublished, CPU-exclusive Glassy arena. Resources are
/// supplied by the device owner, including a real VM0 mapping of only the
/// MQD page. The caller must install the five IOMMU runs and hold the
/// VMID and 64-bit doorbell exclusively before submitting to MES.
/// This function never publishes an address or accesses a register.
pub(crate) fn prepare_glass(
    arena: &mut [u8],
    device: super::radeon::Inventory,
    resources: super::glass_queue::Resources,
    vmid: u8,
) -> Result<(Binding, u64), super::glass_queue::Error> {
    use super::glass_queue::{stage_program, Error, BYTES, COUNTERS, EOP, MQD, ROOT, VA};
    if arena.len() != BYTES || resources.cpu != arena.as_mut_ptr() as usize {
        return Err(Error::Mapping);
    }
    let gfx = device.graphics().gc;
    if gfx.0 != 11 || resources.adapter != device.adapter() {
        return Err(Error::Device);
    }
    let binding = resources.layout(gfx)?;
    let code = super::radeon::programs(binding).ok_or(Error::Device)?.glass;
    let tables = resources.tables()?;
    let mqd = Placement {
        mqd_vm0: resources.mqd_vm0,
        ring: VA,
        read_index: VA + (COUNTERS + 64) as u64,
        write_index: VA + COUNTERS as u64,
        eop: VA + EOP as u64,
        doorbell_dword: resources.bell_dword,
        vmid,
        atomics_ack: false,
    }
    .descriptor(binding, &tables, &device)
    .ok_or(Error::Mapping)?;
    // No partial contents on failure. Clear every counter, reserved word,
    // guard and previous command before installing this chip's program.
    stage_program(arena, code)?;
    for (dst, word) in arena[MQD..ROOT].chunks_exact_mut(4).zip(mqd) {
        dst.copy_from_slice(&word.to_le_bytes());
    }
    for (dst, word) in arena[ROOT..].chunks_exact_mut(8).zip(tables.image()) {
        dst.copy_from_slice(&word.to_le_bytes());
    }
    Ok((binding, tables.root()))
}

fn valid_crc(image: &[u8], expected: u32) -> bool {
    let mut crc = u32::MAX;
    for &byte in &image[32..] {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc == expected
}
