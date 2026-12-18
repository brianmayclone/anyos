//! PCI handoff observations shared by UEFI and the bootstrap processor.
//! These are necessary conditions only. Firmware/SMM policy still belongs
//! to the platform owner. No boot argument can assert exclusive ownership.
pub const TAG: u8 = 0xd2;
pub const OFFSET: usize = 256;
const CAPACITY: usize = 192;
const SIGNATURE: u32 = u32::from_le_bytes(*b"PCI1");
const FLUSHED: u8 = 1;
const MASTER: u8 = 2;
const PENDING: u8 = 4;
const BRIDGE: u8 = 8;
type Result<T> = core::result::Result<T, &'static str>;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Function {
    pub id: u32,
    pub class_rev: u32,
    pub bdf: u16,
    pub header: u8,
    flags: u8,
}
impl Function {
    const EMPTY: Self = Self {
        id: 0,
        class_rev: 0,
        bdf: 0,
        header: 0,
        flags: 0,
    };
    /// Read only the conventional PCI configuration header and PCIe device
    /// status. Do not follow malformed capability chains or assume PCIe.
    pub fn sample(
        bdf: u16,
        flushed: bool,
        mut read: impl FnMut(u8) -> Option<u32>,
    ) -> Result<Self> {
        let id = read(0).ok_or("PCI ID")?;
        let command = read(4).ok_or("PCI command")?;
        let class_rev = read(8).ok_or("PCI class")?;
        let header = (read(12).ok_or("PCI header")? >> 16) as u8;
        if matches!(id as u16, 0 | 0xffff)
            || command == u32::MAX
            || class_rev == u32::MAX
            || header & 127 > 1
        {
            return Err("unsupported PCI function");
        }
        let mut flags = if flushed { FLUSHED } else { 0 };
        if command & 4 != 0 {
            flags |= MASTER;
        }
        if header & 127 == 1 && class_rev >> 16 == 0x0604 {
            flags |= BRIDGE;
        }
        if command & (1 << 20) != 0 {
            let mut next = read(0x34).ok_or("PCI capability pointer")? as u8;
            let mut seen = 0u64;
            while next != 0 {
                if next < 0x40 || next & 3 != 0 || seen & (1 << (next / 4)) != 0 {
                    return Err("invalid PCI capability list");
                }
                seen |= 1 << (next / 4);
                let cap = read(next).ok_or("PCI capability")?;
                if cap as u8 == 0x10 {
                    if next > 0xf4 || cap & (15 << 16) == 0 {
                        return Err("invalid PCIe capability");
                    }
                    if read(next + 8).ok_or("PCIe device status")? & (1 << 21) != 0 {
                        flags |= PENDING;
                    }
                }
                next = (cap >> 8) as u8;
            }
        }
        Ok(Self {
            id,
            class_rev,
            bdf,
            header,
            flags,
        })
    }
    pub(crate) fn armed(self) -> bool {
        self.flags & PENDING != 0 || self.flags & (MASTER | BRIDGE) == MASTER
    }
}

#[repr(C)]
pub struct Inventory {
    signature: u32,
    count: u16,
    owner: u16,
    entries: [Function; CAPACITY],
    check: u32,
}
const _: () = assert!(OFFSET + core::mem::size_of::<Inventory>() <= 4096);
#[derive(Default, Debug, PartialEq, Eq)]
pub struct Status {
    pub functions: usize,
    pub flush_failed: usize,
    pub armed_before: usize,
    pub armed_after: usize,
}
impl Status {
    /// Neither PCI bus mastering nor a pending transaction may be
    /// observed on an endpoint at either side of the firmware boundary.
    /// This does not constitute a device-specific shutdown guarantee.
    pub fn drained(&self) -> bool {
        self.functions != 0
            && self.flush_failed == 0
            && self.armed_before == 0
            && self.armed_after == 0
    }
}
impl Inventory {
    pub fn new(owner: u16) -> Self {
        Self {
            signature: 0,
            count: 0,
            owner,
            entries: [Function::EMPTY; CAPACITY],
            check: 0,
        }
    }
    pub fn push(&mut self, entry: Function) -> Result<()> {
        let n = self.count as usize;
        if n >= CAPACITY || self.signature != 0 {
            return Err("PCI inventory unavailable");
        }
        let at = self.entries[..n]
            .binary_search_by_key(&entry.bdf, |e| e.bdf)
            .err()
            .ok_or("duplicate PCI function")?;
        self.entries.copy_within(at..n, at + 1);
        self.entries[at] = entry;
        self.count += 1;
        Ok(())
    }
    fn checksum(&self) -> u32 {
        // Corruption detection only. The bootloader is part of the TCB.
        let mut word = SIGNATURE ^ u32::from(self.owner) ^ ((self.count as u32) << 16);
        for e in &self.entries[..self.count as usize] {
            for n in [
                e.id,
                e.class_rev,
                e.bdf as u32 | (e.header as u32) << 16 | (e.flags as u32) << 24,
            ] {
                word = (word ^ n).wrapping_mul(0x01000193);
            }
        }
        word
    }
    /// Called only after ExitBootServices has succeeded.
    pub fn seal(&mut self) {
        self.signature = SIGNATURE;
        self.check = self.checksum();
    }
    pub fn compare(
        &self,
        owner: u16,
        devices: usize,
        mut live: impl FnMut(u16) -> Result<Function>,
    ) -> Result<Status> {
        if self.signature != SIGNATURE
            || self.owner != owner
            || !(1..=CAPACITY).contains(&devices)
            || self.count as usize != devices
            || self.check != self.checksum()
        {
            return Err("invalid or incomplete PCI handoff");
        }
        let mut status = Status {
            functions: devices,
            ..Status::default()
        };
        let mut previous = None;
        let mut gop = false;
        for &e in &self.entries[..devices] {
            let current = live(e.bdf)?;
            if previous.is_some_and(|p| e.bdf <= p)
                || e.bdf != current.bdf
                || e.id != current.id
                || e.class_rev != current.class_rev
                || e.header != current.header
                || e.flags & !15 != 0
            {
                return Err("PCI inventory changed");
            }
            previous = Some(e.bdf);
            gop |= e.bdf == owner && e.class_rev >> 24 == 3;
            status.flush_failed += (e.flags & FLUSHED == 0) as usize;
            status.armed_before += e.armed() as usize;
            status.armed_after += current.armed() as usize;
        }
        if !gop {
            return Err("missing GOP function");
        }
        Ok(status)
    }
}
