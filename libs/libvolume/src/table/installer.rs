//! Reserve a private ESP and data partition without moving existing volumes.
use super::*;

pub const ESP_SECTORS: u64 = 31 * 2048;
pub const MIN_DATA: u64 = 2 * 1024 * 2048;
const ESP: [u8; 16] = [
    0x28, 0x73, 0x2a, 0xc1, 0x1f, 0xf8, 0xd2, 0x11, 0xba, 0x4b, 0, 0xa0, 0xc9, 0x3e, 0xc9, 0x3b,
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Destination {
    pub start: u64,
    pub sectors: u64,
    pub alongside: bool,
    /// Explicitly replace this GPT basic-data partition while retaining all
    /// other GPT entries. None selects an unallocated region or empty disk.
    pub replace_partition: Option<u8>,
    reset: bool,
    identity: [u8; 16],
    checksum: u32,
}

pub fn inspect(d: &impl Disk) -> Result<Destination> {
    inspect_table(d, &Table::load(d)?)
}

/// Enumerate the individually selectable regions of a validated disk.
/// Whole-disk replacement remains the separate inspect_reset operation.
pub fn destinations(d: &impl Disk) -> Result<Vec<Destination>> {
    destinations_table(d, &Table::load(d)?)
}

fn inspect_table(d: &impl Disk, table: &Table) -> Result<Destination> {
    if let Some(g) = &table.gpt {
        if empty_slots(g) < 2 {
            return Err("Two free GPT entries are required.");
        }
    }
    destinations_table(d, table)?
        .into_iter()
        .filter(|region| region.replace_partition.is_none())
        .max_by_key(|region| region.sectors)
        .ok_or(SPACE)
}

fn empty_slots(g: &Gpt) -> usize {
    g.entries
        .chunks_exact(128)
        .filter(|e| e.iter().all(|&b| b == 0))
        .count()
}

fn destinations_table(d: &impl Disk, table: &Table) -> Result<Vec<Destination>> {
    if d.sectors() > u32::MAX as u64 {
        return Err(SPACE);
    }
    let mut regions = Vec::new();
    let (identity, checksum) = table.gpt.as_ref().map_or(([0; 16], 0), |g| {
        let mut metadata = g.entries.clone();
        metadata.extend_from_slice(&g.headers[0]);
        metadata.extend_from_slice(&g.headers[1]);
        (g.headers[0][56..72].try_into().unwrap(), crc(&metadata))
    });
    let mut add = |start: u64, end: u64, replace_partition: Option<u8>| {
        let start = start.div_ceil(2048) * 2048;
        let end = end / 2048 * 2048;
        let sectors = end.saturating_sub(start);
        if sectors >= ESP_SECTORS + MIN_DATA {
            regions.push(Destination {
                start,
                sectors,
                alongside: table.is_gpt(),
                replace_partition,
                reset: false,
                identity,
                checksum,
            });
        }
    };
    if let Some(g) = &table.gpt {
        let slots = empty_slots(g);
        if slots >= 2 {
            for (start, sectors) in table.layout().gaps() {
                add(start, start + sectors, None);
            }
        }
        if slots >= 1 {
            for p in &table.parts {
                if p.kind == 0xbd && !p.protected && !p.active {
                    add(p.start, p.end(), Some(p.index));
                }
            }
        }
    } else {
        if !table.parts.is_empty()
            || read(d, 0, 34)?.iter().any(|&v| v != 0)
            || read(d, d.sectors().saturating_sub(33), 33)?
                .iter()
                .any(|&v| v != 0)
        {
            return Err("Select an empty disk or unallocated GPT space.");
        }
        add(2048, d.sectors().saturating_sub(33), None);
    }
    regions.sort_by_key(|region| region.start);
    Ok(regions)
}

/// Capture both ends even if a damaged or foreign table cannot be parsed.
/// This path is only for a separately confirmed whole-device replacement.
pub fn reset_fingerprint(d: &impl Disk) -> Result<u32> {
    if !(MIN_DATA..=u32::MAX as u64).contains(&d.sectors()) {
        return Err(SPACE);
    }
    let mut bytes = read(d, 0, 34)?;
    bytes.extend_from_slice(&read(d, d.sectors() - 33, 33)?);
    Ok(crc(&bytes))
}

pub fn inspect_reset(d: &impl Disk) -> Result<Destination> {
    let checksum = reset_fingerprint(d)?;
    let sectors = d.sectors().saturating_sub(2048 + 33) / 2048 * 2048;
    if sectors < ESP_SECTORS + MIN_DATA {
        return Err(SPACE);
    }
    Ok(Destination {
        start: 2048, sectors, alongside: false, replace_partition: None, reset: true, identity: [0; 16], checksum,
    })
}

/// Initialize an empty table with no filesystem writes. Both old GPT
/// headers must disappear when converting to MBR.
pub fn initialize(d: &impl Disk, guid: Option<[u8; 16]>) -> Result<Plan> {
    let n = d.sectors();
    if !(4096..=u32::MAX as u64).contains(&n) {
        return Err(SPACE);
    }
    let mut plan = Plan::default();
    let mut mbr = vec![0; 512];
    mbr[510..].copy_from_slice(&[0x55, 0xaa]);
    if let Some(id) = guid {
        if id == [0; 16] { return Err(BAD); }
        empty_gpt(n - 1, id).stage(d, &mut plan)?;
        mbr[450] = 0xee;
        mbr[451..454].fill(0xff);
        put32(&mut mbr, 454, 1);
        put32(&mut mbr, 458, (n - 1) as u32);
    } else {
        plan.stage(d, n - 33, vec![0; 33 * 512])?;
        plan.stage(d, 1, vec![0; 33 * 512])?;
    }
    plan.stage(d, 0, mbr)?;
    Ok(plan)
}

/// Explicit destructive operation. No change to normal delete, format,
/// type or resize policy, including on an installed system.
pub fn remove_partition(d: &impl Disk, index: u8) -> Result<Plan> {
    let mut table = Table::load(d)?;
    let part = table.parts.iter_mut().find(|p| p.index == index).ok_or(BAD)?;
    part.protected = false;
    part.active = false;
    let mut plan = Plan::default();
    table.edit(d, Edit::Delete(index), &mut plan)?;
    Ok(plan)
}

fn empty_gpt(last: u64, id: [u8; 16]) -> Gpt {
    let header = |at, other, entries| {
        let mut h = vec![0; 512];
        h[..8].copy_from_slice(b"EFI PART");
        put32(&mut h, 8, 0x10000);
        put32(&mut h, 12, 92);
        put64(&mut h, 24, at);
        put64(&mut h, 32, other);
        put64(&mut h, 40, 34);
        put64(&mut h, 48, last - 33);
        h[56..72].copy_from_slice(&id);
        put64(&mut h, 72, entries);
        put32(&mut h, 80, 128);
        put32(&mut h, 84, 128);
        h
    };
    Gpt {
        headers: [header(1, last, 2), header(last, 1, last - 32)],
        entries: vec![0; 128 * 128],
    }
}

/// Language of the start options in the unused code area of the boot sector.
/// Updates check the files of this volume strictly, so it is not a file.
/// `bootloader/uefi/src/language.rs` reads it.
const LANGUAGE_AT: usize = 448;
const LANGUAGE_MARK: &[u8] = b"anyOS language=";

pub fn set_start_language(esp: &mut [u8], code: &str) {
    let at = LANGUAGE_AT + LANGUAGE_MARK.len();
    if code.len() > 7 || esp.len() < 512 {
        return;
    }
    esp[LANGUAGE_AT..at].copy_from_slice(LANGUAGE_MARK);
    esp[at..at + 8].fill(0);
    esp[at..at + code.len()].copy_from_slice(code.as_bytes());
}

/// Use the same verified writes and rollback as Disk Utility. The ESP image
/// comes from the live medium and is independent of every existing ESP.
pub fn prepare_install(
    d: &impl Disk,
    reviewed: Destination,
    mut esp: Vec<u8>,
    ids: [[u8; 16]; 3],
) -> Result<Plan> {
    let mut plan = Plan::default();
    let (current, existing) = if reviewed.reset {
        (inspect_reset(d)?, None)
    } else {
        let table = Table::load(d)?;
        let current = destinations_table(d, &table)?
            .into_iter()
            .find(|region| *region == reviewed)
            .ok_or("Disk changed. Refresh and retry.")?;
        if table.is_gpt() {
            table.add_read_guards(&mut plan);
        }
        (current, table.gpt)
    };
    if current != reviewed
        || esp.len() != ESP_SECTORS as usize * 512
        || &esp[3..11] != b"ANYOS   "
        || esp[510..512] != [0x55, 0xaa]
        || &esp[54..62] != b"FAT16   "
        || u16le(&esp, 11) != 512
        || ![u16le(&esp, 19) as u64, u32le(&esp, 32) as u64].contains(&ESP_SECTORS)
    {
        return Err("Invalid boot volume or changed partition layout.");
    }
    let last = d.sectors() - 1;
    let mut g = existing.unwrap_or_else(|| empty_gpt(last, ids[0]));
    for (i, id) in ids.iter().enumerate() {
        if *id == [0; 16]
            || ids[..i].contains(id)
            || g.entries.chunks_exact(128).any(|e| e[16..32] == *id)
        {
            return Err(BAD);
        }
    }
    if let Some(index) = reviewed.replace_partition {
        let at = usize::from(index) * 128;
        g.entries[at..at + 128].fill(0);
    }
    let start = reviewed.start;
    put32(&mut esp, 28, start as u32);
    put16(&mut esp, 19, 0);
    put32(&mut esp, 32, ESP_SECTORS as u32);
    plan.stage(d, start, esp)?;
    for (kind, id, from, end, label) in [
        (ESP, ids[1], start, start + ESP_SECTORS, "anyOS EFI"),
        (
            GPT_DATA,
            ids[2],
            start + ESP_SECTORS,
            start + reviewed.sectors,
            "anyOS",
        ),
    ] {
        let e = g
            .entries
            .chunks_exact_mut(128)
            .find(|e| e.iter().all(|&b| b == 0))
            .ok_or(SPACE)?;
        e[..16].copy_from_slice(&kind);
        e[16..32].copy_from_slice(&id);
        put64(e, 32, from);
        put64(e, 40, end - 1);
        for (i, c) in label.encode_utf16().enumerate() {
            put16(e, 56 + 2 * i, c);
        }
    }
    g.stage(d, &mut plan)?;
    if !reviewed.alongside {
        let mut mbr = vec![0; 512];
        mbr[510..].copy_from_slice(&[0x55, 0xaa]);
        mbr[450] = 0xee;
        mbr[451..454].fill(0xff);
        put32(&mut mbr, 454, 1);
        put32(&mut mbr, 458, last as u32);
        plan.stage(d, 0, mbr)?;
    }
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::collections::BTreeMap;

    // Sparse device retains only the partition tables and the beginning of
    // the disk. Writes to a simulated foreign volume are always rejected.
    struct DiskImage {
        front: Vec<u8>,
        backup: Vec<u8>,
    }
    const SECTORS: u64 = 8 * 1024 * 2048;

    impl DiskImage {
        fn range(&self, lba: u64) -> (bool, usize) {
            let backup = lba >= SECTORS - 33;
            let at = if backup { lba - (SECTORS - 33) } else { lba };
            (backup, at as usize * 512)
        }
    }

    impl Disk for DiskImage {
        fn sectors(&self) -> u64 {
            SECTORS
        }
        fn read(&self, lba: u64, buf: &mut [u8]) -> Result<()> {
            let (backup, at) = self.range(lba);
            let area = if backup { &self.backup } else { &self.front };
            buf.copy_from_slice(area.get(at..at + buf.len()).ok_or(IO)?);
            Ok(())
        }
        fn write(&mut self, lba: u64, buf: &[u8]) -> Result<()> {
            let (backup, at) = self.range(lba);
            let area = if backup {
                &mut self.backup
            } else {
                &mut self.front
            };
            area.get_mut(at..at + buf.len())
                .ok_or(IO)?
                .copy_from_slice(buf);
            Ok(())
        }
        fn sync(&self) -> Result<()> {
            Ok(())
        }
    }

    fn media() -> Vec<u8> {
        let mut b = vec![0; ESP_SECTORS as usize * 512];
        b[3..11].copy_from_slice(b"ANYOS   ");
        b[54..62].copy_from_slice(b"FAT16   ");
        b[510..512].copy_from_slice(&[0x55, 0xaa]);
        put16(&mut b, 11, 512);
        put16(&mut b, 19, ESP_SECTORS as u16);
        b
    }

    #[test]
    fn start_language_leaves_the_file_system_alone() {
        let (plain, mut esp) = (media(), media());
        set_start_language(&mut esp, "fr");
        set_start_language(&mut esp, "de");
        assert_eq!(&esp[448..471], b"anyOS language=de\0\0\0\0\0\0");
        assert_eq!((&esp[..448], &esp[471..]), (&plain[..448], &plain[471..]));
        set_start_language(&mut esp, "far too long");
        assert_eq!(&esp[463..466], b"de\0");
    }

    #[derive(Default)]
    struct SparseDisk(BTreeMap<u64, [u8; SECTOR]>);

    impl Disk for SparseDisk {
        fn sectors(&self) -> u64 {
            SECTORS
        }

        fn read(&self, lba: u64, data: &mut [u8]) -> Result<()> {
            for (i, sector) in data.chunks_exact_mut(SECTOR).enumerate() {
                if let Some(saved) = self.0.get(&(lba + i as u64)) {
                    sector.copy_from_slice(saved);
                } else {
                    sector.fill(0);
                }
            }
            Ok(())
        }

        fn write(&mut self, lba: u64, data: &[u8]) -> Result<()> {
            for (i, sector) in data.chunks_exact(SECTOR).enumerate() {
                self.0.insert(lba + i as u64, sector.try_into().unwrap());
            }
            Ok(())
        }

        fn sync(&self) -> Result<()> {
            Ok(())
        }
    }

    const GIB: u64 = 1024 * 2048;
    const TARGET_START: u64 = 5 * GIB / 2;
    const TARGET_END: u64 = TARGET_START + 3 * GIB;

    fn partition(g: &mut Gpt, index: usize, kind: [u8; 16], start: u64, sectors: u64, attrs: u64) {
        let entry = &mut g.entries[index * 128..(index + 1) * 128];
        entry[..16].copy_from_slice(&kind);
        entry[16..32].fill(index as u8 + 10);
        put64(entry, 32, start);
        put64(entry, 40, start + sectors - 1);
        put64(entry, 48, attrs);
    }

    fn layout(disk: &mut SparseDisk, slots: u32, attrs: u64) {
        let mut g = empty_gpt(SECTORS - 1, [1; 16]);
        for h in &mut g.headers {
            put32(h, 80, slots);
        }
        g.entries.truncate(slots as usize * 128);
        partition(&mut g, 0, ESP, TARGET_START - 2048, 2048, 0);
        partition(&mut g, 1, GPT_DATA, TARGET_START, 3 * GIB, attrs);
        partition(&mut g, 2, GPT_DATA, TARGET_END, 2048, 1);
        let mut mbr = vec![0; SECTOR];
        mbr[450] = 0xee;
        put32(&mut mbr, 454, 1);
        put32(&mut mbr, 458, (SECTORS - 1) as u32);
        mbr[510..].copy_from_slice(&[0x55, 0xaa]);
        disk.write(0, &mbr).unwrap();
        let mut plan = Plan::default();
        g.stage(disk, &mut plan).unwrap();
        plan.apply(disk).unwrap();
    }

    #[test]
    fn select_individual_gaps_and_replace_only_the_reviewed_data_partition() {
        let mut disk = SparseDisk::default();
        // An 8 GiB disk has two eligible gaps around three existing entries.
        layout(&mut disk, 128, 0);
        let regions = destinations(&disk).unwrap();
        assert_eq!(regions.len(), 3);
        assert_eq!(regions[0].start, 2048);
        assert_eq!(regions[0].replace_partition, None);
        assert_eq!(regions[1].start, TARGET_START);
        assert_eq!(regions[1].sectors, 3 * GIB);
        assert_eq!(regions[1].replace_partition, Some(1));
        assert_eq!(regions[2].start, TARGET_END + 2048);
        assert_eq!(regions[2].replace_partition, None);
        assert_eq!(inspect(&disk).unwrap(), regions[2]);
        let ids = [[3; 16], [4; 16], [5; 16]];
        let planned = prepare_install(&disk, regions[0], media(), ids).unwrap();
        disk.0.get_mut(&0).unwrap()[440] ^= 1;
        assert!(planned.apply(&mut disk).is_err());
        assert!(!disk.0.contains_key(&regions[0].start));

        // Altering the target's attributes invalidates its reviewed choice.
        layout(&mut disk, 128, 1);
        assert!(prepare_install(&disk, regions[1], media(), ids).is_err());
        assert!(destinations(&disk).unwrap().iter().all(|d| d.replace_partition.is_none()));

        // With only one free slot, gaps cannot reserve two new entries. A
        // replacement can use its old slot and the remaining empty slot.
        layout(&mut disk, 4, 0);
        let original = Table::load(&disk).unwrap().gpt.unwrap().entries;
        let choices = destinations(&disk).unwrap();
        assert_eq!(choices.len(), 1);
        assert_eq!(choices[0].replace_partition, Some(1));
        assert!(inspect(&disk).is_err());
        let before = [0xa5; SECTOR];
        let after = [0x5a; SECTOR];
        disk.write(TARGET_START - 1, &before).unwrap();
        disk.write(TARGET_END, &after).unwrap();
        prepare_install(&disk, choices[0], media(), ids)
            .unwrap()
            .apply(&mut disk)
            .unwrap();
        let table = Table::load(&disk).unwrap();
        assert_eq!(table.part(1).unwrap().start, choices[0].start);
        assert_eq!(table.part(3).unwrap().start, choices[0].start + ESP_SECTORS);
        assert_eq!(table.part(3).unwrap().end(), choices[0].start + choices[0].sectors);
        let entries = table.gpt.unwrap().entries;
        assert_eq!(entries[..128], original[..128]);
        assert_eq!(entries[256..384], original[256..384]);
        assert_eq!(disk.0[&(TARGET_START - 1)], before);
        assert_eq!(disk.0[&TARGET_END], after);
        assert!(destinations(&disk).unwrap().is_empty());
    }

    #[test]
    fn reset_rechecks_table_and_system_delete_requires_explicit_setup_edit() {
        let mut disk = DiskImage {
            front: vec![0; 34 * 1024 * 1024],
            backup: vec![0; 33 * 512],
        };
        let ids = [[1; 16], [2; 16], [3; 16]];
        let stale = inspect_reset(&disk).unwrap();
        disk.front[450] = 7;
        assert!(prepare_install(&disk, stale, media(), ids).is_err());
        let target = inspect_reset(&disk).unwrap();
        prepare_install(&disk, target, media(), ids)
            .unwrap()
            .apply(&mut disk)
            .unwrap();
        assert!(crate::prepare(&disk, Edit::Delete(0)).is_err());
        remove_partition(&disk, 0).unwrap().apply(&mut disk).unwrap();
        let table = Table::load(&disk).unwrap();
        assert!(table.part(0).is_err());
        assert_eq!(table.part(1).unwrap().start, target.start + ESP_SECTORS);
    }

    #[test]
    fn install_keeps_existing_gpt_entries_and_rejects_stale_review() {
        let mut disk = DiskImage {
            front: vec![0; 34 * 1024 * 1024],
            backup: vec![0; 33 * 512],
        };
        disk.front[1024] = 1;
        assert!(inspect(&disk).is_err());
        disk.front[1024] = 0;
        let blank = inspect(&disk).unwrap();
        assert!(!blank.alongside);
        let mut g = empty_gpt(SECTORS - 1, [1; 16]);
        let mut plan = Plan::default();
        let mut mbr = vec![0; 512];
        mbr[450] = 0xee;
        put32(&mut mbr, 454, 1);
        put32(&mut mbr, 458, SECTORS as u32 - 1);
        mbr[510..].copy_from_slice(&[0x55, 0xaa]);
        disk.write(0, &mbr).unwrap();
        g.entries[..16].copy_from_slice(&GPT_DATA);
        g.entries[16..32].fill(2);
        put64(&mut g.entries, 32, 2048);
        put64(&mut g.entries, 40, 4095);
        let original=g.entries[..128].to_vec();
        g.stage(&disk, &mut plan).unwrap();
        plan.apply(&mut disk).unwrap();
        let ids = [[3; 16], [4; 16], [5; 16]];
        assert!(prepare_install(&disk, blank, media(), ids).is_err());
        let target = inspect(&disk).unwrap();
        assert!(target.alongside);
        assert_eq!(target.start, 4096);
        assert_eq!(target.sectors % 2048, 0);
        disk.front[2048 * 512..4096 * 512].fill(0xa5);
        prepare_install(&disk, target, media(), ids)
            .unwrap()
            .apply(&mut disk)
            .unwrap();
        assert!(disk.front[2048 * 512..4096 * 512]
            .iter()
            .all(|&b| b == 0xa5));
        assert_eq!(&disk.front[..512], mbr);
        let verified = Table::load(&disk).unwrap();
        assert_eq!(verified.part(2).unwrap().start, target.start + ESP_SECTORS);
        assert_eq!(verified.gpt.unwrap().entries[..128], original);
    }
}
