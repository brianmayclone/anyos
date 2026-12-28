//! Intel VT-d legacy-mode table formats. All offsets are in bytes or 4 KiB
//! pages. Keep discovery and construction independent of MMIO for host tests.

extern crate alloc;
use self::alloc::vec::Vec;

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

/// The register base of every remapping unit. Only that matters here: what the
/// table says about the devices behind them assigns nothing, and newer
/// firmware describes more there than this code knows.
pub fn enumerate_registers(dmar: &[u8]) -> Result<Vec<u64>> {
    if dmar.len() < 48
        || &dmar[..4] != b"DMAR"
        || u32::from_le_bytes(dmar[4..8].try_into().unwrap()) as usize != dmar.len()
        || dmar.iter().fold(0u8, |sum, b| sum.wrapping_add(*b)) != 0
    {
        return Err("invalid DMAR header or checksum");
    }
    let host_bits = dmar[36].checked_add(1).ok_or("invalid address width")?;
    if !(32..=52).contains(&host_bits) {
        return Err("invalid address width");
    }
    let limit = 1u64 << host_bits;
    let mut records = &dmar[48..];
    let mut registers = Vec::new();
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
            continue;
        }
        if size < 16 {
            return Err("truncated DRHD");
        }
        let base = u64::from_le_bytes(record[8..16].try_into().unwrap());
        if base == 0 || base & 4095 != 0 || base >= limit || registers.contains(&base) {
            return Err("invalid or repeated DRHD");
        }
        registers.push(base);
    }
    if registers.is_empty() {
        return Err("missing DRHD");
    }
    Ok(registers)
}

/// Translation and interrupt remapping. The queue for commands to the unit
/// may stay on: it does not change where a device writes.
pub const LIVE: u32 = (1 << 31) | (1 << 25);
/// Memory that no device may reach, which firmware uses before the start.
const PROTECTED: u32 = 1;
const COMMAND: usize = 0x18;
const STATUS: usize = 0x1c;
const PROTECTION: usize = 0x64;

/// Registers of one unit
pub trait Window {
    fn read(&self, offset: usize) -> u32;
    fn write(&self, offset: usize, value: u32);
    fn wait(&self, ready: impl Fn() -> bool) -> bool;
}

/// Firmware also lists units that are switched off, such as the one of a
/// graphics chip that the user has disabled. Their registers read as ones.
fn absent(unit: &impl Window) -> bool {
    unit.read(0) == u32::MAX && unit.read(8) == u32::MAX && unit.read(12) == u32::MAX
}

fn protects(unit: &impl Window) -> bool {
    unit.read(8) & 0x60 != 0 && unit.read(PROTECTION) & PROTECTED != 0
}

/// Its status with TE also set while it keeps devices from some memory.
pub fn status(unit: &impl Window) -> u32 {
    if absent(unit) {
        return 0;
    }
    unit.read(STATUS) | if protects(unit) { 1 << 31 } else { 0 }
}

/// Switch off what firmware left on. A unit that is off is not written to.
/// Returns the status before and after.
pub fn release(unit: &impl Window) -> (u32, u32) {
    let before = status(unit);
    if before != u32::MAX {
        for bit in [1 << 31, 1 << 25] {
            let now = unit.read(STATUS);
            if !absent(unit) && now & bit != 0 {
                // The other bits here start something once when written.
                unit.write(COMMAND, now & 0x96ff_ffff & !bit);
                unit.wait(|| unit.read(STATUS) & bit == 0);
            }
        }
        if !absent(unit) && protects(unit) {
            unit.write(PROTECTION, unit.read(PROTECTION) & !(1 << 31));
            unit.wait(|| !protects(unit));
        }
    }
    (before, status(unit))
}

/// Failed and all-ones MMIO reads never establish that ordinary untranslated
/// DMA is available.
pub fn all_units_idle(registers: &[u64], mut read_status: impl FnMut(u64) -> Option<u32>) -> bool {
    !registers.is_empty()
        && registers.iter().all(|&base| {
            read_status(base).is_some_and(|s| s != u32::MAX && s & LIVE == 0)
        })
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

#[cfg(test)]
mod read_only_tests {
    use self::alloc::vec;
    use super::*;

    fn finish(mut table: Vec<u8>) -> Vec<u8> {
        let len = (table.len() as u32).to_le_bytes();
        table[4..8].copy_from_slice(&len);
        table[9] = 0;
        table[9] = table.iter().fold(0u8, |sum, b| sum.wrapping_sub(*b));
        table
    }

    fn notebook_dmar() -> Vec<u8> {
        let mut table = vec![0; 48];
        table[..4].copy_from_slice(b"DMAR");
        table[36] = 47;
        // Scoped graphics DRHD, followed by segment-wide DRHD.
        table.extend_from_slice(&[0, 0, 24, 0, 0, 0, 0, 0]);
        table.extend_from_slice(&0xfed9_0000u64.to_le_bytes());
        table.extend_from_slice(&[1, 8, 0, 0, 0, 0, 2, 0]);
        table.extend_from_slice(&[0, 0, 16, 0, 1, 0, 0, 0]);
        table.extend_from_slice(&0xfed9_1000u64.to_le_bytes());
        // Ordinary RMRR for graphics. No DMA mapping ownership is inferred.
        table.extend_from_slice(&[1, 0, 32, 0, 0, 0, 0, 0]);
        table.extend_from_slice(&0x7e00_0000u64.to_le_bytes());
        table.extend_from_slice(&0x7eff_ffffu64.to_le_bytes());
        table.extend_from_slice(&[1, 8, 0, 0, 0, 0, 2, 0]);
        finish(table)
    }

    #[test]
    fn discovers_all_notebook_drhds() {
        let table = notebook_dmar();
        assert!(parse(&table).is_err());
        assert_eq!(
            enumerate_registers(&table),
            Ok(vec![0xfed9_0000, 0xfed9_1000])
        );
        for length in 0..table.len() {
            assert!(enumerate_registers(&table[..length]).is_err());
        }
        // A length, a register base that is not aligned, a base listed twice.
        for (offset, value) in [(50, 3), (50, 12), (56, 1), (81, 0)] {
            let mut malformed = table.clone();
            malformed[offset] = value;
            assert!(
                enumerate_registers(&finish(malformed)).is_err(),
                "offset {offset}"
            );
        }
    }

    #[test]
    fn checks_every_unit_and_rejects_live_or_failed_status() {
        let registers = enumerate_registers(&notebook_dmar()).unwrap();
        let mut visited = Vec::new();
        assert!(all_units_idle(&registers, |base| {
            visited.push(base);
            Some(0)
        }));
        assert_eq!(visited, registers);
        assert!(all_units_idle(&registers, |_| Some(1 << 26)));
        for status in [1 << 31, 1 << 25, u32::MAX] {
            assert!(!all_units_idle(&registers, |base| Some(
                if base == registers[1] { status } else { 0 }
            )));
        }
        assert!(!all_units_idle(&registers, |base| (base == registers[0]).then_some(0)));
        assert!(!all_units_idle(&[], |_| Some(0)));
    }

    #[test]
    fn newer_tables_are_read() {
        let mut table = notebook_dmar();
        // Size of the register set, more flags, structures of later versions.
        table[53] = 1;
        table[37] = 0x0f;
        table.extend_from_slice(&[6, 0, 16, 0, 0, 0, 0, 0, 1, 8, 1, 0, 0, 0, 2, 0]);
        table.extend_from_slice(&[9, 0, 4, 0]);
        assert_eq!(enumerate_registers(&finish(table)), Ok(vec![0xfed9_0000, 0xfed9_1000]));
    }

    struct Unit {
        regs: core::cell::RefCell<[u32; 32]>,
        writes: core::cell::Cell<usize>,
        obeys: bool,
    }
    impl Window for Unit {
        fn read(&self, offset: usize) -> u32 {
            self.regs.borrow()[offset / 4]
        }
        fn write(&self, offset: usize, value: u32) {
            self.writes.set(self.writes.get() + 1);
            if !self.obeys {
                return;
            }
            match offset {
                0x18 => {
                    assert_eq!(value & !0x96ff_ffff, 0, "starts something");
                    self.regs.borrow_mut()[7] = value;
                }
                0x64 => self.regs.borrow_mut()[25] = value & (1 << 31) | value >> 31,
                _ => panic!("write to {offset:x}"),
            }
        }
        fn wait(&self, ready: impl Fn() -> bool) -> bool {
            ready()
        }
    }
    fn unit(status: u32, protection: u32, obeys: bool) -> Unit {
        let mut regs = [0; 32];
        (regs[0], regs[2], regs[3]) = (0x50, 0x4066_0462, 0xd2_008c);
        (regs[7], regs[25]) = (status, protection);
        Unit { regs: regs.into(), writes: 0.into(), obeys }
    }

    #[test]
    fn firmware_leftovers_are_switched_off() {
        // Nothing is written when nothing is on, the queue alone may stay.
        for status in [0, 1 << 26] {
            let u = unit(status, 0, true);
            assert_eq!((release(&u), u.writes.get()), ((status, status), 0));
        }
        let u = unit(0xc600_0000, 0x8000_0001, true);
        let (before, after) = release(&u);
        assert_eq!((before, after & LIVE), (0xc600_0000, 0));
        assert_eq!(after & 1 << 26, 1 << 26, "the queue was cut off");
        // Protected memory alone also keeps devices out.
        let u = unit(0, 0x8000_0001, true);
        assert_eq!(release(&u), (1 << 31, 0));
        // One that does not obey stays reported.
        assert_ne!(release(&unit(1 << 31, 0, false)).1 & LIVE, 0);
        // One that is not there.
        let u = Unit { regs: [u32::MAX; 32].into(), writes: 0.into(), obeys: true };
        assert_eq!((release(&u), u.writes.get()), ((0, 0), 0));
    }
}
