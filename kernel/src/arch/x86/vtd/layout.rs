//! Intel VT-d legacy-mode table formats. All offsets are in bytes or 4 KiB
//! pages. Keep discovery and construction independent of MMIO for host tests.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unit {
    pub registers: u64,
    pub host_bits: u8,
    requesters: [u64; 4],
}

impl Unit {
    pub fn covers(&self, rid: u8) -> bool {
        self.requesters[rid as usize / 64] & (1u64 << (rid % 64)) != 0
    }
}

pub type Result<T> = core::result::Result<T, &'static str>;

/// Support one DRHD with include-all or explicit bus-0 endpoints.
/// Never silently omit another remapper,
/// a reserved DMA region, or a device with different routing requirements.
pub fn parse(dmar: &[u8]) -> Result<Unit> {
    if dmar.len() < 48
        || &dmar[..4] != b"DMAR"
        || u32::from_le_bytes(dmar[4..8].try_into().unwrap()) as usize != dmar.len()
        || dmar.iter().fold(0u8, |sum, b| sum.wrapping_add(*b)) != 0
    {
        return Err("invalid DMAR header or checksum");
    }
    let host_bits = dmar[36]
        .checked_add(1)
        .ok_or("invalid DMAR address width")?;
    if !(32..=52).contains(&host_bits) {
        return Err("unsupported DMAR address width");
    }
    let mut records = &dmar[48..];
    let mut unit = None;
    while !records.is_empty() {
        let header = records.get(..4).ok_or("truncated DMAR structure")?;
        let kind = u16::from_le_bytes([header[0], header[1]]);
        let size = u16::from_le_bytes([header[2], header[3]]) as usize;
        if !(4..=records.len()).contains(&size) {
            return Err("invalid DMAR structure length");
        }
        let record = &records[..size];
        records = &records[size..];
        if kind != 0 {
            return Err("additional DMAR structures (including RMRR) unsupported");
        }
        if size < 16 || unit.is_some() || record[4] > 1 || record[5..8] != [0; 3] {
            return Err("requires one 4 KiB DRHD in segment 0");
        }
        let registers = u64::from_le_bytes(record[8..16].try_into().unwrap());
        if registers == 0 || registers & 4095 != 0 || registers >= 1u64 << host_bits {
            return Err("invalid DRHD register base");
        }
        let all = record[4] == 1;
        let mut requesters = if all { [u64::MAX; 4] } else { [0; 4] };
        let mut scopes = &record[16..];
        while !scopes.is_empty() {
            if scopes.len() < 8 {
                return Err("truncated DRHD scope");
            }
            let len = scopes[1] as usize;
            if !(8..=scopes.len()).contains(&len) || len % 2 != 0 {
                return Err("invalid DRHD scope length");
            }
            match scopes[0] {
                1 if !all && len == 8 && scopes[5] == 0 && scopes[6] < 32 && scopes[7] < 8 => {
                    let rid = (scopes[6] << 3) | scopes[7];
                    requesters[rid as usize / 64] |= 1u64 << (rid % 64);
                }
                // IOAPIC/HPET scopes describe interrupt sources only.
                3 | 4 => {}
                _ => return Err("unsupported DRHD device scope"),
            }
            scopes = &scopes[len..];
        }
        unit = Some(Unit {
            registers,
            host_bits,
            requesters,
        });
    }
    unit.ok_or("no DRHD")
}

#[derive(Debug, Clone, Copy)]
pub struct Capabilities {
    pub aw: u64,
    pub iotlb: usize,
    pub flush_tables: bool,
    pub drain: u64,
}

impl Capabilities {
    pub fn new(version: u32, cap: u64, ecap: u64) -> Result<Self> {
        // Major version 6 removes register-based invalidation. Do not try to
        // take over a queued/scalable configuration or assume legacy support.
        if !(1..=5).contains(&(version >> 4)) || cap == u64::MAX || ecap == u64::MAX {
            return Err("unsupported VT-d version");
        }
        if ecap & (1 << 6) == 0 {
            return Err("no pass-through support for other boot devices");
        }
        let aw = match (cap >> 8) & 0x1f {
            0b010 => 1,
            0b100 | 0b110 => 2,
            _ => return Err("requires 39- or 48-bit AGAW"),
        };
        let iotlb = ((ecap >> 8) & 0x3ff) as usize * 16 + 8;
        if !(0x88..4096).contains(&iotlb) {
            return Err("invalid or out-of-page IOTLB offset");
        }
        Ok(Self {
            aw,
            iotlb,
            flush_tables: ecap & 1 == 0,
            drain: ((cap >> 54) & 3) << 48,
        })
    }
}

/// One 4 MiB IOVA window in the 32-bit device address space. The backing
/// pages may live anywhere inside the remapper's host address width.
pub const BASE: u64 = 0x1000_0000;
pub const PAGES: usize = 7;

#[derive(Clone, Copy)]
#[repr(u64)]
pub enum Access {
    Read = 1,
    Write = 2,
    ReadWrite = 3,
}

// Root, bus-0 context, PML4 (unused at AW=1), PDPT, PD and two PTs.
// All tables, including unused entries, start fully zeroed.
#[repr(C, align(4096))]
pub struct Tables(pub(super) [[u64; 512]; PAGES]);
const _: () = assert!(core::mem::size_of::<Tables>() == PAGES * 4096);

impl Tables {
    pub fn populate(
        &mut self,
        phys: u64,
        unit: Unit,
        caps: Capabilities,
        requester: u8,
        devices: &[bool; 256],
        pages: impl Iterator<Item = (u64, Access)>,
    ) -> Result<usize> {
        let limit = 1u64 << unit.host_bits;
        if phys == 0 || phys & 4095 != 0 || phys > limit - PAGES as u64 * 4096 {
            return Err("bad table address");
        }
        if !devices[requester as usize] || !unit.covers(requester) {
            return Err("unlisted DMA requester");
        }
        let addr = |page: u64| phys + page * 4096;
        self.0[0][0] = addr(1) | 1;
        // TT=10b and DID 1 preserve existing devices' physical addresses.
        // Leave unenumerated functions non-present. Only the chosen requester
        // gets DID 2 and a second-stage page table with fault reporting on.
        for (i, _) in devices
            .iter()
            .enumerate()
            .filter(|(i, present)| **present && unit.covers(*i as u8))
        {
            self.0[1][2 * i] = 0b1001;
            self.0[1][2 * i + 1] = (1 << 8) | caps.aw;
        }
        let entry = 2 * requester as usize;
        self.0[1][entry] = addr(4 - caps.aw) | 1;
        self.0[1][entry + 1] = (2 << 8) | caps.aw;
        if caps.aw == 2 {
            self.0[2][0] = addr(3) | 3;
        }
        self.0[3][0] = addr(4) | 3;
        let mut n = 0;
        for (frame, access) in pages {
            if n == 1024
                || frame == 0
                || frame >= limit
                || frame & 4095 != 0
                || (phys..addr(PAGES as u64)).contains(&frame)
                || frame == unit.registers
            {
                return Err("bad DMA page or window full");
            }
            let index = 5 + n / 512;
            self.0[4][(BASE >> 21) as usize + n / 512] = addr(index as u64) | 3;
            self.0[index][n % 512] = frame | access as u64;
            n += 1;
        }
        if n == 0 {
            return Err("empty DMA window");
        }
        Ok(n)
    }
}
