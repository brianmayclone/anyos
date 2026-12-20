//! Offline NTFS shrinking. The upstream filesystem editor receives a
//! bounded partition image over a descendant-only local socket. Writes
//! stay in memory until the resulting filesystem and table are reviewed.
use super::*;
use alloc::collections::BTreeMap;
use table::{Edit, Part, Table};

pub const HELPER_PATH: &str = "/System/libexec/ntfsresize-bridge";

const MAX_REQUEST: usize = 64 * 1024;
const INVALID: &str = "Select a clean, unprotected NTFS data partition.";
const BAD_SIZE: &str = "NTFS can only be shrunk to a smaller supported size.";
const ENGINE: &str =
    "NTFS resize failed. Check Windows for filesystem errors and shut it down fully.";

struct SectorChange {
    before: [u8; SECTOR],
    after: [u8; SECTOR],
    first_write: usize,
}

struct Overlay<'a, D> {
    disk: &'a D,
    part: Part,
    sectors: BTreeMap<u64, SectorChange>,
    checks: BTreeMap<(u64, usize), u32>,
    writes: usize,
}

impl<'a, D: Disk> Overlay<'a, D> {
    fn new(disk: &'a D, part: Part) -> Self {
        Self {
            disk,
            part,
            sectors: BTreeMap::new(),
            checks: BTreeMap::new(),
            writes: 0,
        }
    }

    fn size(&self) -> u64 {
        self.part.sectors * SECTOR as u64
    }

    fn bounds(&self, offset: u64, len: usize) -> Result<(u64, usize, usize)> {
        if len > MAX_REQUEST
            || offset
                .checked_add(len as u64)
                .is_none_or(|end| end > self.size())
        {
            return Err(IO);
        }
        let skip = (offset % SECTOR as u64) as usize;
        Ok((offset / SECTOR as u64, skip, (skip + len).div_ceil(SECTOR)))
    }

    fn snapshot(&mut self, first: u64, count: usize) -> Result<Vec<u8>> {
        // Never hold an entire NTFS $MFT/bitmap in memory solely for
        // validation. Keep a compact digest per distinct raw read range.
        // Bound this map separately, including sparse metadata reads.
        const MAX_CHECKS: usize = LIMIT / 64;
        let mut original = vec![0; count * SECTOR];
        self.disk.read(self.part.start + first, &mut original)?;
        let digest = table::crc(&original);
        if let Some(previous) = self.checks.get(&(first, count)) {
            if *previous != digest {
                return Err("Disk changed. Refresh and retry.");
            }
        } else {
            if self.checks.len() >= MAX_CHECKS {
                return Err(MEMORY);
            }
            self.checks.insert((first, count), digest);
        }
        for (i, bytes) in original.chunks_exact(SECTOR).enumerate() {
            if let Some(change) = self.sectors.get(&(first + i as u64)) {
                if bytes != change.before {
                    return Err("Disk changed. Refresh and retry.");
                }
            }
        }
        Ok(original)
    }

    fn read(&mut self, offset: u64, out: &mut [u8]) -> Result<()> {
        let (first, skip, count) = self.bounds(offset, out.len())?;
        if out.is_empty() {
            return Ok(());
        }
        let mut buf = self.snapshot(first, count)?;
        for (i, sector) in buf.chunks_exact_mut(SECTOR).enumerate() {
            if let Some(change) = self.sectors.get(&(first + i as u64)) {
                sector.copy_from_slice(&change.after);
            }
        }
        out.copy_from_slice(&buf[skip..skip + out.len()]);
        Ok(())
    }

    fn write(&mut self, offset: u64, data: &[u8]) -> Result<()> {
        let (first, skip, count) = self.bounds(offset, data.len())?;
        if data.is_empty() {
            return Ok(());
        }
        let original = self.snapshot(first, count)?;
        let mut updates = Vec::with_capacity(count);
        let mut total = self.sectors.len();
        for (i, bytes) in original.chunks_exact(SECTOR).enumerate() {
            let sector = first + i as u64;
            let before: [u8; SECTOR] = bytes.try_into().unwrap();
            let existing = self.sectors.get(&sector);
            let mut after = existing.map_or(before, |change| change.after);
            let start = i * SECTOR;
            let local_start = skip.saturating_sub(start);
            let local_end = (skip + data.len() - start).min(SECTOR);
            let source = start + local_start - skip;
            after[local_start..local_end]
                .copy_from_slice(&data[source..source + local_end - local_start]);
            if after == before {
                if existing.is_some() {
                    total -= 1;
                    updates.push((sector, None));
                }
            } else {
                if existing.is_none() {
                    total += 1;
                }
                let first_write = existing.map_or_else(
                    || {
                        let next = self.writes;
                        self.writes += 1;
                        next
                    },
                    |change| change.first_write,
                );
                updates.push((
                    sector,
                    Some(SectorChange {
                        before,
                        after,
                        first_write,
                    }),
                ));
            }
        }
        if total > (LIMIT - 34 * 2 * SECTOR) / SECTOR {
            return Err(MEMORY);
        }
        for (sector, change) in updates {
            match change {
                Some(change) => {
                    self.sectors.insert(sector, change);
                }
                None => {
                    self.sectors.remove(&sector);
                }
            }
        }
        Ok(())
    }

    fn into_plan(self) -> Plan {
        let mut plan = Plan::default();
        let mut changed = Vec::new();
        plan.checks.extend(
            self.checks
                .into_iter()
                .map(|((lba, count), digest)| (self.part.start + lba, count, digest)),
        );
        for (sector, change) in self.sectors {
            if change.before != change.after {
                changed.push((
                    change.first_write,
                    self.part.start + sector,
                    change.before,
                    change.after,
                ));
            }
        }
        // Preserve upstream's ordering of first modifications (dirty flag,
        // destination data, and metadata), then the new partition table.
        changed.sort_unstable_by_key(|(order, _, _, _)| *order);
        for (_, lba, before, after) in changed {
            if let Some(last) = plan.writes.last_mut().filter(|w| {
                w.after.len() < MAX_REQUEST && w.lba + (w.after.len() / SECTOR) as u64 == lba
            }) {
                last.before.extend_from_slice(&before);
                last.after.extend_from_slice(&after);
            } else {
                plan.writes.push(Write {
                    lba,
                    before: before.to_vec(),
                    after: after.to_vec(),
                });
            }
            plan.bytes += SECTOR;
        }
        plan
    }
}

fn boot_geometry(boot: &[u8; SECTOR]) -> Result<(u64, u64)> {
    if &boot[3..11] != b"NTFS    "
        || boot[510..512] != [0x55, 0xaa]
        || u16le(boot, 11) != 512
        || !boot[13].is_power_of_two()
        || boot[13] > 128
    {
        return Err(INVALID);
    }
    let cluster = boot[13] as u64;
    let sectors = u64le(boot, 40);
    if sectors == 0 || u64le(boot, 48) >= sectors / cluster || u64le(boot, 56) >= sectors / cluster
    {
        return Err(INVALID);
    }
    Ok((cluster, sectors))
}

fn load_boot<D: Disk>(overlay: &mut Overlay<'_, D>, sector: u64) -> Result<[u8; SECTOR]> {
    let mut data = [0; SECTOR];
    overlay.read(sector * SECTOR as u64, &mut data)?;
    Ok(data)
}

fn prepare_with<D: Disk>(
    disk: &D,
    index: u8,
    new_sectors: u64,
    run: impl FnOnce(&mut Overlay<'_, D>, u64) -> Result<()>,
) -> Result<Plan> {
    let table = Table::load(disk)?;
    let part = table.part(index)?;
    if !resize_candidate(part, table.is_gpt(), "NTFS") {
        return Err(INVALID);
    }
    if !(24..part.sectors).contains(&new_sectors) {
        return Err(BAD_SIZE);
    }
    let mut overlay = Overlay::new(disk, part);
    let original = load_boot(&mut overlay, 0)?;
    let (cluster, old_total) = boot_geometry(&original)?;
    let expected = (new_sectors - 1) / cluster * cluster;
    if old_total >= part.sectors || expected >= old_total || expected < cluster {
        return Err(BAD_SIZE);
    }
    // Validate the mirrored boot sector before trusting the geometry.
    let backup = load_boot(&mut overlay, part.sectors - 1)?;
    if backup != original && load_boot(&mut overlay, old_total)? != original {
        return Err(INVALID);
    }
    run(&mut overlay, new_sectors * SECTOR as u64)?;
    let boot = load_boot(&mut overlay, 0)?;
    if boot_geometry(&boot)? != (cluster, expected) {
        return Err(ENGINE);
    }
    if boot[28..32] != original[28..32] || boot[72..80] != original[72..80] {
        return Err(ENGINE);
    }
    // The upstream exact-byte resize normally writes this sector itself.
    // Verify it, rather than trusting a successful exit alone.
    if load_boot(&mut overlay, new_sectors - 1)? != boot {
        return Err(ENGINE);
    }
    if Table::load(disk)? != table {
        return Err("Disk changed. Refresh and retry.");
    }
    let mut plan = overlay.into_plan();
    table.add_read_guards(&mut plan);
    table.edit(disk, Edit::Resize(index, new_sectors), &mut plan)?;
    Ok(plan)
}

#[cfg(target_os = "none")]
mod guest {
    use super::*;
    use anyos_std::{net::LxeStream, process, sys};

    const TIMEOUT: u32 = 180_000;
    const TRANSPORT: &str = "NTFS resize helper connection failed.";

    struct Child {
        tid: u32,
        exit: Option<u32>,
    }

    impl Child {
        fn status(&mut self) -> Option<u32> {
            if self.exit.is_none() {
                let status = process::try_waitpid(self.tid);
                if status != process::STILL_RUNNING && status != process::STOPPED {
                    self.exit = Some(status);
                }
            }
            self.exit
        }
    }

    impl Drop for Child {
        fn drop(&mut self) {
            if self.status().is_none() {
                process::kill(self.tid);
                process::waitpid(self.tid);
            }
        }
    }

    fn timed_out(start: u32) -> bool {
        sys::uptime_ms().wrapping_sub(start) >= TIMEOUT
    }

    fn read_exact(socket: &LxeStream, out: &mut [u8]) -> Result<bool> {
        let mut done = 0;
        let mut start = sys::uptime_ms();
        let mut polls = 0;
        while done < out.len() {
            match socket.read(&mut out[done..]) {
                0 if done == 0 => return Ok(false),
                n if n > 0 && n as usize <= out.len() - done => {
                    done += n as usize;
                    start = sys::uptime_ms();
                    polls = 0;
                }
                -11 if !timed_out(start) => {
                    if polls < 16 {
                        process::yield_cpu();
                        polls += 1;
                    } else {
                        process::sleep(2);
                    }
                }
                _ => return Err(TRANSPORT),
            }
        }
        Ok(true)
    }

    fn write_all(socket: &LxeStream, data: &[u8]) -> Result<()> {
        let mut done = 0;
        let mut start = sys::uptime_ms();
        let mut polls = 0;
        while done < data.len() {
            match socket.write(&data[done..]) {
                n if n > 0 && n as usize <= data.len() - done => {
                    done += n as usize;
                    start = sys::uptime_ms();
                    polls = 0;
                }
                -11 if !timed_out(start) => {
                    if polls < 16 {
                        process::yield_cpu();
                        polls += 1;
                    } else {
                        process::sleep(2);
                    }
                }
                _ => return Err(TRANSPORT),
            }
        }
        Ok(())
    }

    fn serve<D: Disk>(socket: &LxeStream, overlay: &mut Overlay<'_, D>) -> Result<()> {
        let mut header = [0; 16];
        while read_exact(socket, &mut header)? {
            let op = u32le(&header, 0);
            let len = u32le(&header, 4) as usize;
            let offset = u64le(&header, 8);
            if len > MAX_REQUEST {
                return Err(TRANSPORT);
            }
            let mut data = vec![0; len];
            let result = match op {
                1 => overlay.read(offset, &mut data).map(|_| len as u64),
                2 => {
                    if !read_exact(socket, &mut data)? {
                        return Err(TRANSPORT);
                    }
                    overlay.write(offset, &data).map(|_| len as u64)
                }
                3 if len == 0 && offset == 0 => Ok(overlay.size()),
                4 if len == 0 && offset == 0 => Ok(0),
                _ => return Err(TRANSPORT),
            };
            let mut reply = [0; 12];
            match result {
                Ok(value) => reply[4..].copy_from_slice(&value.to_le_bytes()),
                Err(_) => reply[..4].copy_from_slice(&5u32.to_le_bytes()),
            }
            write_all(socket, &reply)?;
            result?;
            if op == 1 {
                write_all(socket, &data)?;
            }
        }
        Ok(())
    }

    fn run<D: Disk>(overlay: &mut Overlay<'_, D>, new_bytes: u64) -> Result<()> {
        // The live installer may lack a populated LXE rootfs, including
        // its /tmp directory. Kernel-local pathname sockets need only
        // a missing final component, so bind directly at its root.
        let path = format!("/anyos-ntfs-{}.sock", process::getpid());
        let listener = LxeStream::listen(&path).map_err(|errno| {
            anyos_std::println!("ntfsresize: listen failed ({})", errno);
            TRANSPORT
        })?;
        let args = format!("{path} {new_bytes}");
        let tid = process::lxe_spawn(HELPER_PATH, &args);
        if tid == u32::MAX || tid == 0 {
            return Err("NTFS resize helper is unavailable.");
        }
        let mut child = Child { tid, exit: None };
        let start = sys::uptime_ms();
        let connection = loop {
            if let Some(connection) = listener.accept().map_err(|errno| {
                anyos_std::println!("ntfsresize: accept failed ({})", errno);
                TRANSPORT
            })? {
                break connection;
            }
            if let Some(status) = child.status() {
                anyos_std::println!("ntfsresize: exited before connecting ({})", status);
                return Err(TRANSPORT);
            }
            if timed_out(start) {
                return Err(TRANSPORT);
            }
            process::sleep(2);
        };
        serve(&connection, overlay)?;
        drop(connection);
        let start = sys::uptime_ms();
        loop {
            if let Some(status) = child.status() {
                return match status {
                    0 => Ok(()),
                    2 => Err(
                        "NTFS is dirty or hibernated. Run chkdsk and shut down Windows completely.",
                    ),
                    3 => Err("NTFS cannot be shrunk to this size. Choose a larger size."),
                    _ => Err(ENGINE),
                };
            }
            if timed_out(start) {
                return Err(TRANSPORT);
            }
            process::sleep(2);
        }
    }

    /// Run the entire resize into a bounded in-memory image. Applying the
    /// returned plan is separately authorized by the offline guest adapter.
    pub fn prepare_shrink(disk: &crate::guest::Raw, index: u8, new_sectors: u64) -> Result<Plan> {
        prepare_with(disk, index, new_sectors, run)
    }
}

#[cfg(target_os = "none")]
pub use guest::prepare_shrink;

#[cfg(test)]
mod tests {
    use super::*;

    struct Image(Vec<u8>);
    impl Disk for Image {
        fn sectors(&self) -> u64 {
            (self.0.len() / SECTOR) as u64
        }
        fn read(&self, lba: u64, data: &mut [u8]) -> Result<()> {
            let offset = lba as usize * SECTOR;
            data.copy_from_slice(self.0.get(offset..offset + data.len()).ok_or(IO)?);
            Ok(())
        }
        fn write(&mut self, lba: u64, data: &[u8]) -> Result<()> {
            let offset = lba as usize * SECTOR;
            self.0
                .get_mut(offset..offset + data.len())
                .ok_or(IO)?
                .copy_from_slice(data);
            Ok(())
        }
        fn sync(&self) -> Result<()> {
            Ok(())
        }
    }

    const START: u64 = 2048;
    const OLD: u64 = 16384;
    const NEW: u64 = 8192;

    fn fixture() -> Image {
        let mut disk = Image(vec![0; 32768 * SECTOR]);
        prepare(&disk, Edit::Create(START, OLD, 7))
            .unwrap()
            .apply(&mut disk)
            .unwrap();
        let mut boot = [0; SECTOR];
        boot[3..11].copy_from_slice(b"NTFS    ");
        put16(&mut boot, 11, 512);
        boot[13] = 8;
        put64(&mut boot, 40, OLD - 1);
        put64(&mut boot, 48, 4);
        put64(&mut boot, 56, 5);
        boot[510..512].copy_from_slice(&[0x55, 0xaa]);
        disk.write(START, &boot).unwrap();
        disk.write(START + OLD - 1, &boot).unwrap();
        disk.0[(START + OLD) as usize * SECTOR..].fill(0xab);
        disk
    }

    fn engine(overlay: &mut Overlay<'_, Image>, size: u64) -> Result<()> {
        let mut boot = load_boot(overlay, 0)?;
        let mut original = [0; 30];
        overlay.read(19 * SECTOR as u64, &mut original)?;
        overlay.write(99 * SECTOR as u64 + 500, &[0x12; 30])?;
        overlay.write(99 * SECTOR as u64 + 505, &[0x34; 5])?;
        let mut data = [0; 30];
        overlay.read(99 * SECTOR as u64 + 500, &mut data)?;
        assert_eq!(&data[..5], &[0x12; 5]);
        assert_eq!(&data[5..10], &[0x34; 5]);
        assert_eq!(&data[10..], &[0x12; 20]);
        put64(&mut boot, 40, (size / SECTOR as u64 - 1) / 8 * 8);
        overlay.write(0, &boot)?;
        overlay.write(size - SECTOR as u64, &boot)
    }

    #[test]
    fn bounded_overlay_is_transactional_and_protects_read_dependencies() {
        let mut disk = fixture();
        let original = disk.0.clone();
        let plan = prepare_with(&disk, 0, NEW, engine).unwrap();
        assert_eq!(disk.0, original);
        let dependency = (START + 19) as usize * SECTOR;
        disk.0[dependency] = 1;
        let changed = disk.0.clone();
        assert!(plan.apply(&mut disk).is_err());
        assert_eq!(disk.0, changed);
        disk.0[dependency] = 0;
        prepare_with(&disk, 0, NEW, engine)
            .unwrap()
            .apply(&mut disk)
            .unwrap();
        assert_eq!(Table::load(&disk).unwrap().part(0).unwrap().sectors, NEW);
        let mut primary = [0; SECTOR];
        let mut secondary = [0; SECTOR];
        disk.read(START, &mut primary).unwrap();
        disk.read(START + NEW - 1, &mut secondary).unwrap();
        assert_eq!(primary, secondary);
        assert_eq!(boot_geometry(&primary).unwrap(), (8, NEW - 8));
        assert!(disk.0[(START + OLD) as usize * SECTOR..]
            .iter()
            .all(|&b| b == 0xab));
    }

    #[test]
    fn identical_and_reverted_writes_do_not_consume_changed_sector_budget() {
        let disk = fixture();
        let part = Table::load(&disk).unwrap().part(0).unwrap();
        let mut overlay = Overlay::new(&disk, part);
        let data = [0; MAX_REQUEST];
        for i in 1..16 {
            overlay.write(i * MAX_REQUEST as u64, &data).unwrap();
        }
        assert!(overlay.sectors.is_empty());
        assert!(!overlay.checks.is_empty());
        overlay.write(12345, &[1, 2, 3]).unwrap();
        assert_eq!(overlay.sectors.len(), 1);
        overlay.write(12345, &[0; 3]).unwrap();
        assert!(overlay.sectors.is_empty());
        assert!(overlay.into_plan().writes.is_empty());
    }

    #[test]
    fn reject_out_of_extent_and_incomplete_resize() {
        let disk = fixture();
        let initial = disk.0.clone();
        assert!(prepare_with(&disk, 0, NEW, |o, _| { o.write(o.size() - 1, &[0, 0]) }).is_err());
        assert!(prepare_with(&disk, 0, NEW, |_, _| Ok(())).is_err());
        assert!(prepare_with(&disk, 0, OLD, engine).is_err());
        assert_eq!(disk.0, initial);
    }
}
