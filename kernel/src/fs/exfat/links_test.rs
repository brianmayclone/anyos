//! Hard links across simulated power failures. The disk keeps a log of the
//! writes since the last flush. A crash stores a random part of these sectors.
use super::*;
use crate::kunit::TestContext;
use crate::sync::spinlock::Spinlock;
use alloc::format;

const DISK: u8 = 29;
const HEAP: u32 = 32;
const CLUSTERS: u32 = 500;
const SECTORS: u32 = HEAP + CLUSTERS * 8;
const FILES: usize = 6;

struct Disk {
    stored: Vec<u8>,
    log: Vec<(u32, [u8; 512])>,
    flushes: u32,
}

static MEDIUM: Spinlock<Disk> = Spinlock::new(Disk { stored: Vec::new(), log: Vec::new(), flushes: 0 });
pub(super) static TORN: AtomicU64 = AtomicU64::new(0);

fn read(_: u8, lba: u32, count: u32, out: &mut [u8]) -> bool {
    let disk = MEDIUM.lock();
    let start = lba as usize * 512;
    let len = count as usize * 512;
    if start + len > disk.stored.len() { return false; }
    out[..len].copy_from_slice(&disk.stored[start..start + len]);
    for (at, data) in disk.log.iter().filter(|(at, _)| (lba..lba + count).contains(at)) {
        out[(at - lba) as usize * 512..][..512].copy_from_slice(data);
    }
    true
}

fn write(_: u8, lba: u32, count: u32, data: &[u8]) -> bool {
    let mut disk = MEDIUM.lock();
    for i in 0..count {
        disk.log.push((lba + i, data[i as usize * 512..][..512].try_into().unwrap()));
    }
    true
}

pub(super) fn flushed(id: u8) {
    if id == DISK { store(|| true); }
}

fn store(mut keep: impl FnMut() -> bool) {
    let mut disk = MEDIUM.lock();
    for (lba, data) in core::mem::take(&mut disk.log) {
        if keep() { disk.stored[lba as usize * 512..][..512].copy_from_slice(&data); }
    }
    disk.flushes += 1;
}

fn format() {
    let mut image = vec![0u8; SECTORS as usize * 512];
    image[..11].copy_from_slice(b"\xeb\x76\x90EXFAT   ");
    image[72..80].copy_from_slice(&(SECTORS as u64).to_le_bytes());
    for (at, value) in [(80, 24u32), (84, 4), (88, HEAP), (92, CLUSTERS), (96, 3), (100, 7)] {
        image[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    image[108..111].copy_from_slice(&[9, 3, 1]);
    for i in 0..4 { image[24 * 512 + i * 4..][..4].fill(0xff); }
    image[HEAP as usize * 512] = 3; // Clusters 2 (bitmap) and 3 (root).
    let root = (HEAP as usize + 8) * 512;
    image[root] = 0x81;
    image[root + 20..root + 24].copy_from_slice(&2u32.to_le_bytes());
    image[root + 24..root + 32].copy_from_slice(&(CLUSTERS as u64).div_ceil(8).to_le_bytes());
    *MEDIUM.lock() = Disk { stored: image, log: Vec::new(), flushes: 0 };
    crate::fs::blockcache::invalidate_disk(DISK);
}

struct Random(u64);
impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 20) as usize % n
    }
}

fn content(file: usize) -> Vec<u8> {
    (0..700 + file * 3100).map(|i| (i * 7 + file * 31 + (i >> 9)) as u8).collect()
}

fn inode_of(fs: &ExFatFs, dir: u32, name: &str) -> Result<(u32, u64, Option<u32>), FsError> {
    match fs.lookup_in_dir(dir, name) {
        Ok((inode, _, size, ..)) => Ok((inode, size, None)),
        Err(FsError::HardLink(id)) => {
            let (inode, _, size, ..) = fs.lookup_in_dir(fs.shard(id)?, &links::object_name(id))?;
            Ok((inode, size, Some(id)))
        }
        Err(e) => Err(e),
    }
}

/// Every name must have the content of its file, and every object the right
/// number of names. Returns the number of names for each file.
fn verify(fs: &ExFatFs, dirs: [u32; 2], emptied: &[bool; FILES]) -> Result<[u32; FILES], String> {
    let mut found = [0; FILES];
    let mut names: BTreeMap<u32, u32> = BTreeMap::new();
    let mut streams = BTreeSet::new();
    for dir in dirs {
        for entry in fs.read_dir(dir).map_err(|e| format!("{e:?}"))? {
            let Some(rest) = entry.name.strip_prefix('f') else { continue };
            let file = rest.as_bytes()[0] as usize - b'0' as usize;
            let (inode, size, id) = inode_of(fs, dir, &entry.name).map_err(|e| format!("{} {e:?}", entry.name))?;
            let mut data = vec![0; size as usize];
            let n = fs.read_file(inode, 0, &mut data).map_err(|e| format!("{e:?}"))?;
            data.truncate(n);
            // The entry of a deleted plain file can outlive its clusters.
            if id.is_none() && emptied[file] { continue; }
            if data != content(file) || entry.size != size {
                let (first, contiguous) = decode_inode(inode);
                return Err(format!(
                    "content of {}: {} of {} bytes, link {:?}, cluster {} {} next {:?}",
                    entry.name, n, size, id, first, contiguous, fs.next_cluster(first)
                ));
            }
            found[file] += 1;
            match id {
                Some(id) => *names.entry(id).or_insert(0) += 1,
                None if !streams.insert(decode_inode(inode).0) => return Err(format!("{} shares a stream", entry.name)),
                None => {}
            }
        }
    }
    for (&id, &count) in &names {
        let stored = fs.link_count(id).map_err(|e| format!("{e:?}"))?;
        if stored != count { return Err(format!("object {id:x}: count {stored}, names {count}")); }
        if !streams.insert(fs.object(id).unwrap().first_cluster) { return Err(format!("object {id:x} shares a stream")); }
    }
    let mut objects = 0;
    if let Ok((store, ..)) = fs.lookup_in_dir(fs.root_cluster, links::STORE) {
        for shard in fs.read_dir(decode_inode(store).0).map_err(|e| format!("{e:?}"))? {
            if shard.file_type != FileType::Directory { return Err(String::from("marker left")); }
            let dir = fs.lookup_in_dir(decode_inode(store).0, &shard.name).map_err(|e| format!("{e:?}"))?.0;
            objects += fs.read_dir(decode_inode(dir).0).map_err(|e| format!("{e:?}"))?.len();
        }
    }
    if objects != names.len() { return Err(format!("{objects} objects, {} used", names.len())); }
    Ok(found)
}

fn round(seed: u64) -> Result<(), String> {
    let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let fail = |e: FsError| format!("{e:?}");
    format();
    let mut fs = ExFatFs::new(DISK as u32, 0).map_err(fail)?;
    let dirs = [fs.root_cluster, fs.create_dir(fs.root_cluster, "d").map_err(fail)?];
    let mut names: Vec<Vec<(u32, String)>> = Vec::new();
    let mut serial = 0;
    let mut fresh = |random: &mut Random, file: usize| {
        serial += 1;
        // Different lengths move entries across sector boundaries.
        (dirs[random.below(2)], format!("f{file}-{serial}{}", "x".repeat(random.below(40))))
    };
    for file in 0..FILES {
        let (dir, name) = fresh(&mut random, file);
        fs.create_file(dir, &name).map_err(fail)?;
        let (inode, size) = fs.write_file(0, 0, &content(file), 0).map_err(fail)?;
        fs.update_entry(dir, &name, size, inode).map_err(fail)?;
        names.push(vec![(dir, name)]);
    }
    fs.link_barrier().map_err(fail)?;
    let mut emptied = [false; FILES];
    for _ in 0..random.below(24) {
        let file = random.below(FILES);
        if names[file].is_empty() { continue; }
        let pick = random.below(names[file].len());
        let (dir, name) = names[file][pick].clone();
        match random.below(10) {
            0..=4 => {
                let (to, new) = fresh(&mut random, file);
                fs.move_to_store(dir, &name).map_err(fail)?;
                fs.add_name(dir, &name, to, &new).map_err(fail)?;
                names[file].push((to, new));
            }
            5 | 6 => {
                fs.delete_file(dir, &name).map_err(fail)?;
                names[file].remove(pick);
                emptied[file] |= names[file].is_empty();
            }
            // Like any plain file, one without links can lose its name here.
            7 if matches!(fs.lookup_in_dir(dir, &name), Err(FsError::HardLink(_))) => {
                let (to, new) = fresh(&mut random, file);
                fs.rename_entry(dir, &name, to, &new).map_err(fail)?;
                names[file][pick] = (to, new);
            }
            8 => {
                let unused = fs.orphans().to_vec();
                if !unused.is_empty() { fs.release_objects(&unused).map_err(fail)?; }
            }
            9 => fs.settle_links().map_err(fail)?,
            _ => {}
        }
    }
    if seed % 5 == 0 {
        // Clean end: exact result without a check.
        let unused = fs.orphans().to_vec();
        fs.release_objects(&unused).map_err(fail)?;
        fs.settle_links().map_err(fail)?;
        fs.link_barrier().map_err(fail)?;
    } else {
        if random.below(2) == 0 { fs.flush_metadata().map_err(fail)?; }
        crate::fs::blockcache::writeback_flush(DISK);
        let share = random.below(9);
        store(|| random.below(8) < share);
    }
    drop(fs);
    for mount in 0..2 {
        crate::fs::blockcache::invalidate_disk(DISK);
        let fs = ExFatFs::new(DISK as u32, 0).map_err(fail)?;
        let found = verify(&fs, dirs, &emptied).map_err(|e| format!("mount {mount}: {e}"))?;
        for file in 0..FILES {
            let expected = names[file].len() as u32;
            if (seed % 5 == 0 && found[file] != expected) || (!emptied[file] && found[file] == 0) {
                return Err(format!("mount {mount}: file {file} has {} names, expected {expected}", found[file]));
            }
        }
        crate::fs::blockcache::writeback_flush(DISK);
        store(|| true);
    }
    Ok(())
}

pub(crate) fn test(ctx: &mut TestContext) {
    crate::drivers::storage::blockdev::mark_removable(DISK);
    crate::drivers::storage::register_device_io(DISK, read, write);
    let before = TORN.load(AtomicOrdering::Relaxed);
    let mut failed = 0;
    // ANYOS_KUNIT_SEED extends the search without making every run longer.
    let first = option_env!("ANYOS_KUNIT_SEED").and_then(|s| s.parse().ok()).unwrap_or(1u64);
    for seed in first..first + 1500 {
        if let Err(e) = round(seed) {
            crate::serial_println!("    hard links, seed {}: {}", seed, e);
            failed += 1;
            if failed == 10 { break; }
        }
    }
    let torn = TORN.load(AtomicOrdering::Relaxed) - before;
    crate::serial_println!("    hard links: {} half-stored names repaired", torn);
    crate::drivers::storage::unregister_device_io(DISK);
    *MEDIUM.lock() = Disk { stored: Vec::new(), log: Vec::new(), flushes: 0 };
    ctx.expect_eq(failed, 0, "files survive interrupted writes");
    ctx.expect_true(torn > 0, "the test covers names across two sectors");
}
