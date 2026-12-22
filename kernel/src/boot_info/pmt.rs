//! Diagnostic metadata only. The kernel never maps a BAR from this record.
pub const TAG: u8 = 0xd4;
pub const WITH_LPSS: u8 = 0xd5;
pub const OFFSET: usize = 288;
pub const MAX: usize = 32;

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Record {
    pub guid: u32,
    pub size: u32,
    pub revision: u8,
    pub bar: u8,
    pub reserved: u16,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Report {
    pub signature: u32,
    pub bdf: u16,
    pub count: u16,
    pub records: [Record; MAX],
}

const _: () = assert!(OFFSET + core::mem::size_of::<Report>() <= 4096);

impl Report {
    pub fn entries(&self) -> Option<&[Record]> {
        if self.signature != u32::from_le_bytes(*b"PMT1") {
            return None;
        }
        let entries = self.records.get(..self.count as usize)?;
        entries
            .iter()
            .all(|r| {
                r.guid != 0
                    && r.guid != u32::MAX
                    && r.revision == 1
                    && r.bar < 6
                    && r.size != 0
                    && r.size <= 0xffff * 4
                    && r.size % 4 == 0
                    && r.reserved == 0
            })
            .then_some(entries)
    }
}
