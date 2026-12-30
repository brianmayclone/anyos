//! Validated primary MBR and mirrored GPT. Extended/hybrid and foreign
//! layouts are deliberately view-only. A missing signature is never taken
//! as permission to initialize media containing a filesystem.
use super::*;
pub mod installer;

pub(crate) const GPT_DATA: [u8; 16] = [
    0xa2, 0xa0, 0xd0, 0xeb, 0xe5, 0xb9, 0x33, 0x44, 0x87, 0xc0, 0x68, 0xb6, 0xb7, 0x26, 0x99, 0xc7,
];
const BAD: &str = "Damaged, overlapping or unsupported partition table";
const UNSUPPORTED: &str = "This partition type is read-only in Disk Utility.";
const SPACE: &str = "Not enough adjacent unallocated space.";
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Part {
    pub index: u8,
    pub start: u64,
    pub sectors: u64,
    pub kind: u8,
    pub active: bool,
    pub protected: bool,
}
impl Part {
    pub fn end(self) -> u64 {
        self.start + self.sectors
    }
}

#[derive(PartialEq, Eq)]
struct Gpt {
    headers: [Vec<u8>; 2],
    entries: Vec<u8>,
}
impl Gpt {
    fn stage(mut self, d: &impl Disk, plan: &mut Plan) -> Result<()> {
        // Both header checksum fields were zeroed by the validator.
        // Leave the primary valid until replacement of the backup is complete.
        for h in self.headers.iter_mut().rev() {
            put32(h, 88, crc(&self.entries));
            let sum = crc(&h[..92]);
            put32(h, 16, sum);
            plan.stage(d, u64le(h, 72), self.entries.clone())?;
            plan.stage(d, u64le(h, 24), h.clone())?;
        }
        Ok(())
    }
}
/// Where the partitions are, and what is free between them. The kernel tells
/// this to every account, only root may read the table itself.
#[derive(Debug, PartialEq, Eq)]
pub struct Layout {
    pub parts: Vec<Part>,
    pub first: u64,
    pub end: u64,
    pub gpt: bool,
}
impl Layout {
    /// `rows` as `disk_partitions` returns them, 32 bytes each. This is good
    /// enough to show and to ask. A change checks the table itself.
    pub fn listed(rows: &[u8], sectors: u64, gpt: bool) -> Option<Self> {
        if !(4096..=0x1_0000_0000).contains(&sectors) {
            return None;
        }
        // 128 entries of a GPT take 32 sectors, at the end with one header.
        let (first, end) = if gpt { (34, sectors - 33) } else { (1, sectors) };
        let mut parts: Vec<Part> = rows.chunks_exact(32).map(|b| Part {
            index: b[0],
            kind: b[1],
            active: b[2] != 0,
            start: u64le(b, 8),
            sectors: u64le(b, 16),
            protected: if gpt { b[1] != 0xbd } else { b[1] == 0xef },
        }).collect();
        if rows.chunks_exact(32).any(|b| b[3] != gpt as u8) {
            return None;
        }
        parts.sort_by_key(|p| p.start);
        let mut next = first;
        for p in &parts {
            next = p.start.checked_add(p.sectors).filter(|n| p.start >= next && p.sectors != 0 && *n <= end)?;
        }
        Some(Self { parts, first, end, gpt })
    }
    pub fn part(&self, index: u8) -> Option<Part> {
        self.parts.iter().find(|p| p.index == index).copied()
    }
    pub fn space(&self, p: Part) -> u64 {
        space(&self.parts, self.end, p)
    }
    pub fn gaps(&self) -> Vec<(u64, u64)> {
        let mut gaps = Vec::new();
        let mut pos = self.first;
        for p in self
            .parts
            .iter()
            .map(|p| (p.start, p.end()))
            .chain(core::iter::once((self.end, self.end)))
        {
            let aligned = pos.div_ceil(2048) * 2048;
            if aligned < p.0 {
                gaps.push((aligned, p.0 - aligned));
            }
            pos = p.1;
        }
        gaps
    }
}
fn space(parts: &[Part], end: u64, p: Part) -> u64 {
    parts.iter().find(|v| v.start > p.start).map_or(end, |v| v.start) - p.start
}

#[derive(PartialEq, Eq)]
pub struct Table {
    pub parts: Vec<Part>,
    pub first: u64,
    pub end: u64,
    mbr: Vec<u8>,
    gpt: Option<Gpt>,
}

pub(crate) fn crc(data: &[u8]) -> u32 {
    let mut c = u32::MAX;
    for b in data {
        c ^= *b as u32;
        for _ in 0..8 {
            c = (c >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(c & 1));
        }
    }
    !c
}
fn gpt(d: &impl Disk, primary: bool) -> Result<(Vec<u8>, Vec<u8>)> {
    let last = d.sectors() - 1;
    let (here, other) = if primary { (1, last) } else { (last, 1) };
    let mut h = read(d, here, 1)?;
    let len = u32le(&h, 12) as usize;
    let count = u32le(&h, 80);
    let at = u64le(&h, 72);
    if &h[..8] != b"EFI PART"
        || u32le(&h, 8) != 0x10000
        || len != 92
        || u64le(&h, 24) != here
        || u64le(&h, 32) != other
        || u32le(&h, 84) != 128
        || count == 0
        || count > 128
        || count % 4 != 0
    {
        return Err(BAD);
    }
    let claimed = u32le(&h, 16);
    put32(&mut h, 16, 0);
    if crc(&h[..len]) != claimed {
        return Err(BAD);
    }
    let sectors = count as u64 / 4;
    let first = u64le(&h, 40);
    let end = u64le(&h, 48);
    if first > end
        || first < 2 + sectors
        || end >= last.saturating_sub(sectors)
        || at < 2
        || (primary && at > first - sectors)
        || (!primary && (at <= end || at > last - sectors))
    {
        return Err(BAD);
    }
    let entries = read(d, at, sectors)?;
    if crc(&entries) != u32le(&h, 88) {
        return Err(BAD);
    }
    Ok((h, entries))
}
impl Table {
    pub fn load(d: &impl Disk) -> Result<Self> {
        if !(4096..=0x1_0000_0000).contains(&d.sectors()) {
            return Err("Only disks from 2 MiB to 2 TiB are editable.");
        }
        let mut mbr = read(d, 0, 1)?;
        let mut parts = Vec::new();
        if mbr.iter().all(|v| *v == 0) {
            // A volume without a partition table is not an empty disk. Many
            // formats leave the first sector to a boot loader: ext4 starts at
            // sector 2, ISO 9660 at 64, Btrfs at 128.
            if read(d, 0, 2048)?.iter().any(|b| *b != 0)
                || &read(d, d.sectors() - 1, 1)?[..8] == b"EFI PART"
            {
                return Err(BAD);
            }
            mbr[510..].copy_from_slice(&[0x55, 0xaa]);
        }
        if mbr[510..] != [0x55, 0xaa]
            || &mbr[3..11] == b"EXFAT   "
            || &mbr[3..11] == b"NTFS    "
            || &mbr[54..57] == b"FAT"
            || &mbr[82..85] == b"FAT"
        {
            return Err(BAD);
        }
        let mut protective = false;
        for (index, e) in mbr[446..510].chunks_exact(16).enumerate() {
            if e.iter().all(|b| *b == 0) {
                continue;
            }
            if !matches!(e[0], 0 | 0x80) || matches!(e[4], 0 | 0x05 | 0x0f | 0x85) {
                return Err(BAD);
            }
            if e[4] == 0xee {
                if protective || u32le(e, 8) != 1 {
                    return Err(BAD);
                }
                protective = true;
                continue;
            }
            parts.push(Part {
                index: index as u8,
                kind: e[4],
                active: e[0] == 0x80,
                start: u32le(e, 8) as u64,
                sectors: u32le(e, 12) as u64,
                protected: e[4] == 0xef,
            });
        }
        let (first, end, gpt) = if protective {
            if !parts.is_empty() {
                return Err(BAD);
            }
            let (h, entries) = gpt(d, true)?;
            let (b, copy) = gpt(d, false)?;
            if entries != copy || h[40..72] != b[40..72] {
                return Err(BAD);
            }
            for (index, e) in entries.chunks_exact(128).enumerate() {
                if e[..16].iter().all(|v| *v == 0) {
                    continue;
                }
                if e[16..32] == [0; 16]
                    || entries[..index * 128]
                        .chunks_exact(128)
                        .any(|p| p[..16] != [0; 16] && p[16..32] == e[16..32])
                {
                    return Err(BAD);
                }
                let start = u64le(e, 32);
                let sectors = u64le(e, 40)
                    .checked_sub(start)
                    .and_then(|n| n.checked_add(1))
                    .ok_or(BAD)?;
                let data = e[..16] == GPT_DATA;
                parts.push(Part {
                    index: index as u8,
                    start,
                    sectors,
                    kind: if data { 0xbd } else { 0xff },
                    active: false,
                    protected: !data || u64le(e, 48) != 0,
                });
            }
            (
                u64le(&h, 40),
                u64le(&h, 48) + 1,
                Some(Gpt {
                    headers: [h, b],
                    entries,
                }),
            )
        } else {
            if &read(d, 1, 1)?[..8] == b"EFI PART"
                || &read(d, d.sectors() - 1, 1)?[..8] == b"EFI PART"
            {
                return Err(BAD);
            }
            (1, d.sectors(), None)
        };
        parts.sort_by_key(|p| p.start);
        let mut next = first;
        for p in &parts {
            next = p
                .start
                .checked_add(p.sectors)
                .filter(|n| p.start >= next && p.sectors != 0 && *n <= end)
                .ok_or(BAD)?;
        }
        Ok(Self {
            first,
            end,
            parts,
            mbr,
            gpt,
        })
    }
    pub fn is_gpt(&self) -> bool {
        self.gpt.is_some()
    }
    /// Save the exact validated partition metadata as read guards. The
    /// GPT parser retains original headers with their CRC fields cleared.
    pub(crate) fn add_read_guards(&self, plan: &mut Plan) {
        plan.checks.push((0, 1, crc(&self.mbr)));
        if let Some(g) = &self.gpt {
            for h in &g.headers {
                let mut header = h.clone();
                let checksum = crc(&header[..92]);
                put32(&mut header, 16, checksum);
                plan.checks.push((u64le(h, 24), 1, crc(&header)));
                plan.checks.push((
                    u64le(h, 72),
                    g.entries.len() / SECTOR,
                    crc(&g.entries),
                ));
            }
        }
    }
    pub fn part(&self, index: u8) -> Result<Part> {
        self.parts
            .iter()
            .find(|p| p.index == index)
            .copied()
            .ok_or("Partition not found")
    }
    pub fn space(&self, p: Part) -> u64 {
        space(&self.parts, self.end, p)
    }
    pub fn layout(&self) -> Layout {
        Layout { parts: self.parts.clone(), first: self.first, end: self.end, gpt: self.is_gpt() }
    }
    pub(crate) fn edit(mut self, d: &impl Disk, action: Edit, plan: &mut Plan) -> Result<()> {
        match action {
            Edit::CreateGpt(start, n, guid) => {
                if n == 0
                    || start < self.first
                    || start.checked_add(n).is_none_or(|end| {
                        end > self.end
                            || self.parts.iter().any(|p| start < p.end() && end > p.start)
                    })
                {
                    return Err(SPACE);
                }
                let mut g = self.gpt.take().ok_or(UNSUPPORTED)?;
                if guid == [0; 16] || g.entries.chunks_exact(128).any(|e| e[16..32] == guid) {
                    return Err("Invalid partition identifier.");
                }
                let e = g
                    .entries
                    .chunks_exact_mut(128)
                    .find(|e| e[..16] == [0; 16])
                    .ok_or("All GPT entries are in use.")?;
                e.fill(0);
                e[..16].copy_from_slice(&GPT_DATA);
                e[16..32].copy_from_slice(&guid);
                put64(e, 32, start);
                put64(e, 40, start + n - 1);
                return g.stage(d, plan);
            }
            Edit::Create(start, n, kind) => {
                if self.is_gpt() {
                    return Err("Creating new partitions requires MBR.");
                }
                if matches!(kind, 0 | 0x05 | 0x0f | 0x85 | 0xee | 0xef)
                    || n == 0
                    || n > u32::MAX as u64
                    || start == 0
                    || start.checked_add(n).is_none_or(|end| {
                        end > self.end
                            || self.parts.iter().any(|p| start < p.end() && end > p.start)
                    })
                {
                    return Err(SPACE);
                }
                let i = (0..4)
                    .find(|i| self.parts.iter().all(|p| p.index != *i))
                    .ok_or("All four primary MBR slots are in use.")?;
                let e = &mut self.mbr[446 + i as usize * 16..];
                e[1..4].copy_from_slice(&[0xfe, 0xff, 0xff]);
                e[4] = kind;
                e[5..8].copy_from_slice(&[0xfe, 0xff, 0xff]);
                put32(e, 8, start as u32);
                put32(e, 12, n as u32);
            }
            Edit::Resize(i, n) => {
                let p = self.part(i)?;
                if p.protected || p.active {
                    return Err(UNSUPPORTED);
                }
                if n == 0 || n > self.space(p) || n > u32::MAX as u64 {
                    return Err(SPACE);
                }
                if let Some(mut g) = self.gpt.take() {
                    put64(&mut g.entries, 128 * i as usize + 40, p.start + n - 1);
                    return g.stage(d, plan);
                }
                put32(&mut self.mbr, 446 + 16 * i as usize + 12, n as u32);
            }
            Edit::Delete(i) | Edit::Kind(i, _) | Edit::Boot(i) => {
                let p = self.part(i)?;
                if p.protected {
                    return Err(UNSUPPORTED);
                }
                if let Some(mut g) = self.gpt.take() {
                    if !matches!(action, Edit::Delete(_)) {
                        return Err(UNSUPPORTED);
                    }
                    let offset = 128 * i as usize;
                    g.entries[offset..offset + 128].fill(0);
                    return g.stage(d, plan);
                }
                let off = 446 + 16 * i as usize;
                match action {
                    Edit::Delete(_) if !p.active => self.mbr[off..off + 16].fill(0),
                    Edit::Kind(_, k)
                        if !p.active && !matches!(k, 0 | 0x05 | 0x0f | 0x85 | 0xee | 0xef) =>
                    {
                        self.mbr[off + 4] = k
                    }
                    Edit::Boot(_) => {
                        if !p.active && self.parts.iter().any(|v| v.active) {
                            return Err("Clear the existing boot flag first.");
                        }
                        self.mbr[off] ^= 0x80;
                    }
                    _ => return Err(UNSUPPORTED),
                }
            }
        }
        plan.stage(d, 0, self.mbr)
    }
}
#[derive(Clone, Copy, Debug)]
pub enum Edit {
    CreateGpt(u64, u64, [u8; 16]),
    Create(u64, u64, u8),
    Resize(u8, u64),
    Delete(u8),
    Kind(u8, u8),
    Boot(u8),
}
