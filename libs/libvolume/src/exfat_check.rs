//! Read-only check of a whole exFAT volume, for `fsck.exfat`.
//!
//! One bit per cluster records what the files, directories and system files
//! occupy, so the time depends on the number of files and not on its square.
//! Sector addresses are relative to the volume.
use super::*;
use exfat::{boot_checksum, set_checksum};

/// Messages kept per kind. All findings count, also those beyond.
const MESSAGES: usize = 50;
/// Limit of the specification for one directory.
const DIRECTORY: u64 = 256 * 1024 * 1024;
const FAT_BLOCK: usize = 65536;
const BAD_CLUSTER: u32 = 0xffff_fff7;

/// Findings of one severity.
#[derive(Default)]
pub struct Findings {
    pub count: u64,
    pub messages: Vec<String>,
}
impl Findings {
    fn add(&mut self, message: String) {
        self.count += 1;
        if self.messages.len() < MESSAGES {
            self.messages.push(message);
        }
    }
}

#[derive(Default)]
pub struct Report {
    pub directories: u64,
    pub files: u64,
    pub clusters: u64,
    pub cluster_bytes: u64,
    /// Clusters marked as used that nothing refers to.
    pub lost: u64,
    /// The volume is marked as in use, or was not unmounted.
    pub dirty: bool,
    pub errors: Findings,
    pub warnings: Findings,
}
impl Report {
    pub fn clean(&self) -> bool {
        self.errors.count == 0
    }
}

/// Clusters of one stream as (first, count) runs.
type Runs = Vec<(u32, u32)>;

/// A directory that is still to be read.
struct Pending {
    path: String,
    first: u32,
    /// Length in bytes. The root directory has none and ends with its chain.
    length: Option<u64>,
    linear: bool,
}

struct Checker<'a, D: Disk> {
    disk: &'a D,
    fat_start: u64,
    heap: u64,
    count: u32,
    spc: u64,
    /// Blocks of the FAT, read when a chain first needs them.
    fat: Vec<Option<Vec<u8>>>,
    /// One bit per cluster, in the layout of the allocation bitmap.
    used: Vec<u8>,
    bitmap: Option<(u32, u64)>,
    upcase: bool,
    pending: Vec<Pending>,
    report: Report,
}

/// Check the volume without writing to it. Fails only when it cannot be
/// read or is no exFAT volume. Damage is in the report.
pub fn check(disk: &impl Disk) -> Result<Report> {
    let main = read(disk, 0, 12)?;
    if &main[3..11] != b"EXFAT   " {
        return Err("No exFAT volume found.");
    }
    let mut report = Report::default();
    boot_regions(disk, &main, &mut report)?;
    if main[108] != 9 || main[110] != 1 {
        return Err("Only volumes with 512-byte sectors and one FAT can be checked.");
    }
    let (length, fat_start, fat_length) = (u64le(&main, 72), u32le(&main, 80), u32le(&main, 84));
    let (heap, count, root) = (u32le(&main, 88), u32le(&main, 92), u32le(&main, 96));
    let shift = main[109];
    report.dirty = u16le(&main, 106) & 2 != 0;
    let mut wrong = |bad: bool, text: &str| {
        if bad {
            report.errors.add(text.into());
        }
        bad
    };
    // Without a sound geometry nothing else can be located.
    let fat_end = fat_start as u64 + fat_length as u64;
    if wrong(shift > 16, "Boot sector: the cluster size is invalid")
        || wrong(length > disk.sectors(), "Boot sector: the volume is larger than its partition")
        || wrong(
            fat_start < 24 || (fat_length as u64) < (count as u64 * 4 + 8).div_ceil(512),
            "Boot sector: the FAT is misplaced or too short",
        )
        || wrong(
            fat_end > heap as u64 || heap as u64 + ((count as u64) << shift) > length,
            "Boot sector: the clusters are outside of the volume",
        )
        || wrong(count > 0xffff_fff5, "Boot sector: too many clusters")
        || wrong(
            root < 2 || root as u64 >= count as u64 + 2,
            "Boot sector: the root directory is outside of the volume",
        )
    {
        return Ok(report);
    }
    report.cluster_bytes = 512 << shift;
    let mut checker = Checker {
        disk,
        fat_start: fat_start as u64,
        heap: heap as u64,
        count,
        spc: 1 << shift,
        fat: Vec::new(),
        used: vec![0; count.div_ceil(8) as usize],
        bitmap: None,
        upcase: false,
        pending: vec![Pending { path: String::new(), first: root, length: None, linear: false }],
        report,
    };
    checker.fat.resize_with((count as usize * 4 + 8).div_ceil(FAT_BLOCK), || None);
    while let Some(directory) = checker.pending.pop() {
        checker.directory(directory)?;
    }
    checker.allocation()?;
    Ok(checker.report)
}

fn boot_regions(disk: &impl Disk, main: &[u8], report: &mut Report) -> Result<()> {
    let sound = |region: &[u8]| {
        let sum = boot_checksum(region);
        region[510..512] == [0x55, 0xaa]
            && region[11 * 512..].chunks_exact(4).all(|word| u32le(word, 0) == sum)
    };
    if !sound(main) {
        report.errors.add("The main boot region has a wrong signature or checksum".into());
    }
    let backup = read(disk, 12, 12)?;
    if !sound(&backup) {
        report.errors.add("The backup boot region has a wrong signature or checksum".into());
    } else if boot_checksum(&backup) != boot_checksum(main) {
        // The checksum leaves out the flags and the fill level, which only
        // the main region keeps current.
        report.warnings.add("The backup boot region differs from the main one".into());
    }
    Ok(())
}

impl<D: Disk> Checker<'_, D> {
    fn error(&mut self, path: &str, text: &str) {
        self.report.errors.add(format!("{}: {text}", if path.is_empty() { "/" } else { path }));
    }

    fn next(&mut self, cluster: u32) -> Result<u32> {
        let at = cluster as usize * 4;
        let block = at / FAT_BLOCK;
        if self.fat[block].is_none() {
            let size = (self.count as usize * 4 + 8).div_ceil(512) * 512 - block * FAT_BLOCK;
            let sectors = size.min(FAT_BLOCK) / 512;
            let first = self.fat_start + (block * FAT_BLOCK / 512) as u64;
            self.fat[block] = Some(read(self.disk, first, sectors as u64)?);
        }
        Ok(u32le(self.fat[block].as_ref().unwrap(), at % FAT_BLOCK))
    }

    /// Record a cluster. False if it already belongs to something.
    fn occupy(&mut self, cluster: u32) -> bool {
        let (byte, bit) = ((cluster - 2) as usize / 8, 1 << ((cluster - 2) % 8));
        let fresh = self.used[byte] & bit == 0;
        self.used[byte] |= bit;
        self.report.clusters += fresh as u64;
        fresh
    }

    /// Follow a stream and record its clusters. Returns those that are sound,
    /// up to the first problem.
    fn stream(&mut self, path: &str, first: u32, length: Option<u64>, linear: bool) -> Result<Runs> {
        let bytes = self.spc * 512;
        let needed = length.map(|n| n.div_ceil(bytes));
        let mut runs = Runs::new();
        if needed == Some(0) {
            return Ok(runs);
        }
        let mut cluster = first;
        let mut found = 0u64;
        loop {
            if cluster < 2 || cluster - 2 >= self.count {
                self.error(path, match (cluster, found) {
                    (0, 1..) => "the cluster chain leads to a free cluster",
                    (BAD_CLUSTER, 1..) => "the cluster chain leads to a bad cluster",
                    _ => "refers to a cluster outside of the volume",
                });
                break;
            }
            if !self.occupy(cluster) {
                self.error(path, "uses a cluster that is already in use");
                break;
            }
            found += 1;
            match runs.last_mut() {
                Some((start, count)) if *start + *count == cluster => *count += 1,
                _ => runs.push((cluster, 1)),
            }
            if linear {
                if needed == Some(found) {
                    break;
                }
                cluster += 1;
                continue;
            }
            let next = self.next(cluster)?;
            let end = next >= 0xffff_fff8;
            if needed == Some(found) {
                if !end {
                    self.report.warnings.add(format!("{path}: the cluster chain is longer than the file"));
                }
                break;
            }
            if end {
                if needed.is_some() {
                    self.error(path, "the cluster chain ends too early");
                }
                break;
            }
            cluster = next;
        }
        Ok(runs)
    }

    fn contents(&self, runs: &Runs) -> Result<Vec<u8>> {
        let bytes = self.spc as usize * 512;
        let clusters: usize = runs.iter().map(|run| run.1 as usize).sum();
        let mut data = vec![0; clusters * bytes];
        let mut at = 0;
        for &(first, count) in runs {
            let size = count as usize * bytes;
            let lba = self.heap + (first - 2) as u64 * self.spc;
            self.disk.read(lba, &mut data[at..at + size])?;
            at += size;
        }
        Ok(data)
    }

    fn directory(&mut self, dir: Pending) -> Result<()> {
        self.report.directories += 1;
        let root = dir.length.is_none();
        let limit = dir.length.unwrap_or(DIRECTORY);
        let runs = self.stream(&dir.path, dir.first, dir.length, dir.linear)?;
        let size: u64 = runs.iter().map(|run| run.1 as u64).sum::<u64>() * self.spc * 512;
        if limit > DIRECTORY || size > DIRECTORY {
            self.error(&dir.path, "the directory is larger than 256 MiB");
            return Ok(());
        }
        let data = self.contents(&runs)?;
        let mut at = 0;
        while at < data.len() && data[at] != 0 {
            let entry = &data[at..];
            at += 32;
            match entry[0] {
                0x81 if root && entry[1] & 1 == 0 => {
                    if self.bitmap.is_some() {
                        self.error("", "has two allocation bitmaps");
                        continue;
                    }
                    self.bitmap = Some((u32le(entry, 20), u64le(entry, 24)));
                }
                0x82 if root => {
                    if core::mem::replace(&mut self.upcase, true) {
                        self.error("", "has two upcase tables");
                        continue;
                    }
                    self.upcase_table(entry)?;
                }
                0x83 if root => {
                    if entry[1] > 11 {
                        self.error("", "the volume label is too long");
                    }
                }
                0x85 => {
                    let size = (entry[1] as usize + 1) * 32;
                    if size > entry.len() {
                        self.error(&dir.path, "has an incomplete entry");
                        break;
                    }
                    // A damaged count must not hide the entries behind it.
                    if entry[1] >= 2 && entry[32..size].chunks_exact(32).all(|e| e[0] & 0xc0 == 0xc0) {
                        self.file(&dir.path, &entry[..size])?;
                        at += size - 32;
                    } else {
                        self.error(&dir.path, "has an incomplete entry");
                    }
                }
                // Deleted, or an addition that may be ignored.
                kind if kind & 0x80 == 0 || kind & 0x60 == 0x20 => {}
                _ => self.error(&dir.path, "has an entry of an unknown kind or without its file"),
            }
        }
        if root && self.bitmap.is_none() {
            self.error("", "has no allocation bitmap");
        }
        if root && !self.upcase {
            self.error("", "has no upcase table");
        }
        Ok(())
    }

    fn upcase_table(&mut self, entry: &[u8]) -> Result<()> {
        let (first, length) = (u32le(entry, 20), u64le(entry, 24));
        if length == 0 || length > 131072 || length % 2 != 0 {
            self.error("Upcase table", "has a wrong length");
            return Ok(());
        }
        let runs = self.stream("Upcase table", first, Some(length), false)?;
        let data = self.contents(&runs)?;
        if data.len() as u64 >= length {
            let sum = data[..length as usize]
                .iter()
                .fold(0u32, |sum, byte| sum.rotate_right(1).wrapping_add(*byte as u32));
            if sum != u32le(entry, 4) {
                self.error("Upcase table", "has a wrong checksum");
            }
        }
        Ok(())
    }

    /// One file or directory, with all its entries.
    fn file(&mut self, parent: &str, set: &[u8]) -> Result<()> {
        let stream = &set[32..64];
        let units = stream[3] as usize;
        let names = units.div_ceil(15);
        let mut name = Vec::with_capacity(units);
        for entry in set[64..].chunks_exact(32).take(names).filter(|e| e[0] == 0xc1) {
            name.extend(entry[2..].chunks_exact(2).map(|unit| u16le(unit, 0)));
        }
        let complete = units != 0 && name.len() >= units;
        name.truncate(units);
        let path = format!("{parent}/{}", String::from_utf16_lossy(&name));
        if stream[0] != 0xc0 || !complete {
            self.error(&path, "has an incomplete entry");
            return Ok(());
        }
        if set_checksum(set) != u16le(set, 2) {
            self.error(&path, "the entry has a wrong checksum");
        }
        let (valid, first, length) = (u64le(stream, 8), u32le(stream, 20), u64le(stream, 24));
        if valid > length {
            self.error(&path, "has more valid data than its length");
        }
        // Additions of other systems can have clusters of their own.
        for entry in set[64..].chunks_exact(32).skip(names).filter(|e| e[0] == 0xe1 && e[1] & 1 != 0) {
            self.stream(&path, u32le(entry, 20), Some(u64le(entry, 24)), entry[1] & 2 != 0)?;
        }
        let linear = stream[1] & 2 != 0;
        if u16le(set, 4) & 0x10 != 0 {
            self.pending.push(Pending { path, first, length: Some(length), linear });
        } else {
            self.report.files += 1;
            self.stream(&path, first, Some(length), linear)?;
        }
        Ok(())
    }

    /// Compare what the files occupy with the allocation bitmap.
    fn allocation(&mut self) -> Result<()> {
        let Some((first, length)) = self.bitmap else {
            return Ok(());
        };
        let size = self.used.len();
        if length < size as u64 || length.div_ceil(self.spc * 512) > self.count as u64 {
            self.error("Allocation bitmap", "has a wrong length");
            return Ok(());
        }
        let runs = self.stream("Allocation bitmap", first, Some(length), false)?;
        let marked = self.contents(&runs)?;
        if marked.len() < size {
            return Ok(());
        }
        let mut free = 0u64;
        for (i, (used, marked)) in self.used.iter().zip(&marked).enumerate() {
            let real = if i + 1 == size && self.count % 8 != 0 { (1 << (self.count % 8)) - 1 } else { 255 };
            free += (used & !marked).count_ones() as u64;
            self.report.lost += (marked & !used & real).count_ones() as u64;
        }
        if free != 0 {
            self.error("Allocation bitmap", &format!("{free} clusters in use are marked as free"));
        }
        if self.report.lost != 0 {
            self.report.warnings.add(format!(
                "{} clusters are marked as used but belong to no file ({} KiB)",
                self.report.lost,
                self.report.lost * self.spc / 2
            ));
        }
        Ok(())
    }
}
