//! AMD IOMMU host page tables. Fixed 1 GiB starting offset keeps zero,
//! the low DMA region and the MSI aperture outside every reservation.
use super::ivrs::Result;
pub const BASE: u64 = 1 << 30;
pub const PAGE: u64 = 4096;
const R: u64 = 1 << 61;
const W: u64 = 1 << 62;
const FC: u64 = 1 << 60;
pub const DOMAIN: u64 = 1;
// Full unsegmented device table, one page each for commands, events,
// completion word, then L3, L2, L1 page tables in address order.
pub const CMD: usize = 512;
pub const EVENT: usize = 513;
pub const FENCE: usize = 514;
const ROOT: usize = 515;
const DIR: usize = 516;
pub const LEAF: usize = 517;

#[derive(Clone, Copy)]
pub struct Layout {
    pub pages: usize,
    pub bytes: u64,
    pub id: u16,
}
impl Layout {
    pub fn new(id: u16, bytes: u64, bits: u8, align: u64) -> Result<Self> {
        if !(31..=48).contains(&bits)
            || bytes == 0
            || bytes > BASE
            || bytes % PAGE != 0
            || !align.is_power_of_two()
            || !(PAGE..=BASE).contains(&align)
        {
            return Err("unsupported IOVA reservation");
        }
        Ok(Self {
            pages: LEAF + bytes.div_ceil(1 << 21) as usize,
            bytes,
            id,
        })
    }
    pub fn init(self, mem: &mut [u64], phys: u64) -> Result<()> {
        if phys == 0
            || phys % PAGE != 0
            || phys > (1 << 52) - (self.pages as u64 * PAGE)
            || mem.len() != self.pages * 512
        {
            return Err("invalid control memory");
        }
        mem.fill(0);
        // Keep legacy DMA untranslated. Only a quiescent, owned requester
        // changes translation policy. No interrupt remapping or ATS.
        for d in mem[..CMD * 512].chunks_exact_mut(4) {
            d[0] = 3 | R | W;
        }
        let d = self.id as usize * 4;
        mem[d] = 3 | R | W | (3 << 9) | (phys + ROOT as u64 * PAGE);
        mem[d + 1] = DOMAIN;
        mem[ROOT * 512 + 1] = 1 | R | W | (2 << 9) | (phys + DIR as u64 * PAGE);
        for i in 0..self.pages - LEAF {
            mem[DIR * 512 + i] = 1 | R | W | (1 << 9) | (phys + (LEAF + i) as u64 * PAGE);
        }
        Ok(())
    }
    /// Keep multifunction peers in the same isolation group blocked.
    /// V=1 and TV=0 denies transactions. An invalid DTE could pass them through.
    pub fn block_peers(self, mem: &mut [u64], mask: u8) -> Result<()> {
        if self.id & 7 != 0 || mask & 1 != 0 {
            return Err("invalid peer mask");
        }
        for f in 1..8 {
            if mask & (1 << f) != 0 {
                mem[(self.id as usize + f) * 4] = 1;
            }
        }
        Ok(())
    }
    #[cfg(test)]
    pub fn map(
        self,
        mem: &mut [u64],
        control: u64,
        phys: u64,
        iova: u64,
        len: u64,
        writable: bool,
    ) -> Result<()> {
        self.map_leaves(&mut mem[LEAF * 512..], control, phys, iova, len, writable)
    }
    pub fn map_leaves(
        self,
        mem: &mut [u64],
        control: u64,
        phys: u64,
        iova: u64,
        len: u64,
        writable: bool,
    ) -> Result<()> {
        if (phys | iova | len) & (PAGE - 1) != 0
            || phys == 0
            || len == 0
            || len > self.bytes
            || iova < BASE
            || iova > BASE + self.bytes - len
            || phys > (1 << 52) - len
            || (phys < control + self.pages as u64 * PAGE && phys + len > control)
        {
            return Err("invalid DMA range");
        }
        let first = ((iova - BASE) / PAGE) as usize;
        let entries = &mut mem[first..first + (len / PAGE) as usize];
        if entries.iter().any(|&v| v != 0) {
            return Err("IOVA already mapped");
        }
        for (i, p) in entries.iter_mut().enumerate() {
            *p = (phys + i as u64 * PAGE) | 1 | FC | R | if writable { W } else { 0 };
        }
        Ok(())
    }
}

// Handoff, activation and retirement each use a fresh command batch.
// Distinct cookies prevent a stale completion from releasing a later waiter.
pub fn commands(id: u16, completion: u64, cookie: u64) -> [u64; 6] {
    [
        (2 << 60) | id as u64,
        0,
        (3 << 60) | (DOMAIN << 32),
        0x7fff_ffff_ffff_f003,
        (1 << 60) | completion | 1,
        cookie,
    ]
}
