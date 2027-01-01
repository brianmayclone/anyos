//! Hard links across simulated power failures. The disk keeps a log of the
//! writes since the last flush. A crash stores a random part of these sectors.
use super::*;
use crate::kunit::TestContext;
use crate::sync::spinlock::Spinlock;
use alloc::format;

pub(crate) const DISK: u8 = 29;
/// As in the volumes of anyOS, with unused sectors before it.
pub(super) const FAT: u32 = 32;
pub(super) const HEAP: u32 = 40;
const CLUSTERS: u32 = 500;
const SECTORS: u32 = HEAP + CLUSTERS * 8;
const FILES: usize = 6;

pub(crate) struct Disk {
    pub(crate) stored: Vec<u8>,
    pub(super) log: Vec<(u32, [u8; 512])>,
    pub(super) flushes: u32,
}

pub(crate) static MEDIUM: Spinlock<Disk> = Spinlock::new(Disk { stored: Vec::new(), log: Vec::new(), flushes: 0 });
pub(super) static TORN: AtomicU64 = AtomicU64::new(0);

pub(crate) fn read(_: u8, lba: u32, count: u32, out: &mut [u8]) -> bool {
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

pub(crate) fn write(_: u8, lba: u32, count: u32, data: &[u8]) -> bool {
    let mut disk = MEDIUM.lock();
    for i in 0..count {
        disk.log.push((lba + i, data[i as usize * 512..][..512].try_into().unwrap()));
    }
    true
}

/// Whether it is the disk of these tests, which has now stored everything.
pub(crate) fn flushed(id: u8) -> bool {
    if id == DISK { store(|| true); }
    id == DISK
}

/// What the disk holds if the power fails now: all before the last flush, and
/// some of the sectors since then.
pub(crate) fn after_power_failure(random: &mut Random) -> Vec<u8> {
    let disk = MEDIUM.lock();
    let mut image = disk.stored.clone();
    let share = random.below(5);
    for (lba, data) in &disk.log {
        if random.below(4) < share { image[*lba as usize * 512..][..512].copy_from_slice(data); }
    }
    image
}
/// The computer starts again with this on its disk.
pub(crate) fn restart_with(image: Vec<u8>) {
    let mut disk = MEDIUM.lock();
    disk.stored = image;
    disk.log.clear();
}

pub(super) fn store(mut keep: impl FnMut() -> bool) {
    let mut disk = MEDIUM.lock();
    for (lba, data) in core::mem::take(&mut disk.log) {
        if keep() { disk.stored[lba as usize * 512..][..512].copy_from_slice(&data); }
    }
    disk.flushes += 1;
}

pub(crate) fn format() {
    let mut image = vec![0u8; SECTORS as usize * 512];
    image[..11].copy_from_slice(b"\xeb\x76\x90EXFAT   ");
    image[72..80].copy_from_slice(&(SECTORS as u64).to_le_bytes());
    for (at, value) in [(80, FAT), (84, 4), (88, HEAP), (92, CLUSTERS), (96, 3), (100, 7)] {
        image[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    image[108..111].copy_from_slice(&[9, 3, 1]);
    for i in 0..4 { image[FAT as usize * 512 + i * 4..][..4].fill(0xff); }
    image[HEAP as usize * 512] = 3; // Clusters 2 (bitmap) and 3 (root).
    let root = (HEAP as usize + 8) * 512;
    image[root] = 0x81;
    image[root + 20..root + 24].copy_from_slice(&2u32.to_le_bytes());
    image[root + 24..root + 32].copy_from_slice(&(CLUSTERS as u64).div_ceil(8).to_le_bytes());
    *MEDIUM.lock() = Disk { stored: image, log: Vec::new(), flushes: 0 };
    crate::fs::blockcache::invalidate_disk(DISK);
}

pub(crate) struct Random(pub(crate) u64);
impl Random {
    pub(crate) fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 20) as usize % n
    }
}

pub(super) fn content(file: usize) -> Vec<u8> {
    (0..700 + file * 3100).map(|i| (i * 7 + file * 31 + (i >> 9)) as u8).collect()
}

pub(super) fn inode_of(fs: &ExFatFs, dir: u32, name: &str) -> Result<(u32, u64, Option<u32>), FsError> {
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

/// The next number of an object in a round, zero outside of this test. The
/// numbers decide which sectors are written, and so what a crash stores. They
/// follow from the seed, so that a failure comes again.
///
/// Two of three variants put all objects into two folders of the store or into
/// one, so that a sector often has entries of several objects.
static NUMBER: AtomicU64 = AtomicU64::new(0);

pub(super) fn number() -> u32 {
    if NUMBER.load(AtomicOrdering::Relaxed) == 0 { return crate::random::next_u64() as u32; }
    let n = NUMBER.fetch_add(1, AtomicOrdering::Relaxed);
    let mut x = n.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ x >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ x >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
    let id = (x ^ x >> 31) as u32;
    match (n >> 20) % 3 { 1 => id & !0xfe, 2 => id & !0xff, _ => id }
}

#[derive(Clone, Copy, Debug)]
enum Names {
    Short,
    RandomLong,
    // The original #2444 search extended every second name without taking
    // another random number. A random choice would also change the crash.
    AlternatingLong,
}

/// `across` allows entry sets to span sectors as on volumes from other systems.
fn round(seed: u64, variant: u64, across: bool, lengths: Names) -> Result<(), String> {
    super::order::ACROSS_SECTORS.store(across, AtomicOrdering::Relaxed);
    NUMBER.store(variant << 20, AtomicOrdering::Relaxed);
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
        let more = match lengths {
            Names::AlternatingLong if serial % 2 == 0 => 195,
            Names::RandomLong if random.below(2) == 0 => 200,
            _ => 0,
        };
        (dirs[random.below(2)], format!("f{file}-{serial}{}", "x".repeat(more + random.below(40))))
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
        for dir in dirs {
            for _ in 0..2 {
                if !matches!(fs.lookup_in_dir(dir, "missing"), Err(FsError::NotFound)) {
                    return Err("found a missing name".into());
                }
            }
            if !fs.index_agrees(dir) { return Err("the index differs from the directory".into()); }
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

/// "f1" to "F1" is one name on exFAT. The file must not count as its own
/// target, which would be deleted first.
fn change_case() -> Result<(), String> {
    let fail = |e: FsError| format!("{e:?}");
    format();
    let mut fs = ExFatFs::new(DISK as u32, 0).map_err(fail)?;
    let root = fs.root_cluster;
    let full = fs.create_dir(root, "full").map_err(fail)?;
    fs.create_dir(root, "empty").map_err(fail)?;
    for (dir, name, file) in [(root, "f1", 1), (root, "ä.txt", 2), (root, "linked", 3), (full, "inside", 4)] {
        fs.create_file(dir, name).map_err(fail)?;
        let (inode, size) = fs.write_file(0, 0, &content(file), 0).map_err(fail)?;
        fs.update_entry(dir, name, size, inode).map_err(fail)?;
    }
    fs.move_to_store(root, "linked").map_err(fail)?;
    fs.add_name(root, "linked", full, "other").map_err(fail)?;
    let names = |fs: &ExFatFs, dir| -> Result<Vec<String>, String> {
        Ok(fs.read_dir(dir).map_err(fail)?.into_iter().map(|entry| entry.name).collect())
    };
    let same = |fs: &ExFatFs, dir, name: &str, file| -> Result<(), String> {
        let (inode, size, _) = inode_of(fs, dir, name).map_err(|e| format!("{name}: {e:?}"))?;
        let mut data = vec![0; size as usize];
        let len = fs.read_file(inode, 0, &mut data).map_err(fail)?;
        if len != data.len() || data != content(file) { return Err(format!("{name}: other content")); }
        Ok(())
    };
    let count = names(&fs, root)?.len();
    for (old, new) in [
        ("f1", "F1"), ("F1", "f1"), ("ä.txt", "Ä.txt"), ("Ä.txt", "Ä.TXT"),
        ("empty", "Empty"), ("full", "FULL"), ("linked", "Linked"),
    ] {
        fs.rename_entry(root, old, root, new).map_err(|e| format!("{old} to {new}: {e:?}"))?;
        let now = names(&fs, root)?;
        if now.len() != count || !now.iter().any(|name| name == new) || now.iter().any(|name| name == old) {
            return Err(format!("{old} to {new}: {now:?}"));
        }
    }
    let contents = |fs: &ExFatFs| {
        same(fs, root, "f1", 1)?;
        same(fs, root, "Ä.TXT", 2)?;
        same(fs, root, "Linked", 3)?;
        same(fs, full, "other", 3)?;
        same(fs, full, "inside", 4)
    };
    contents(&fs)?;
    fs.settle_links().map_err(fail)?;
    fs.link_barrier().map_err(fail)?;
    fs.flush_metadata().map_err(fail)?;
    drop(fs);
    crate::fs::blockcache::writeback_flush(DISK);
    store(|| true);
    crate::fs::blockcache::invalidate_disk(DISK);
    let mut fs = ExFatFs::new(DISK as u32, 0).map_err(fail)?;
    contents(&fs).map_err(|e| format!("after mounting again: {e}"))?;
    // Another file under the new name is still replaced.
    fs.create_file(root, "g").map_err(fail)?;
    fs.rename_entry(root, "f1", root, "G").map_err(fail)?;
    same(&fs, root, "g", 1)?;
    let now = names(&fs, root)?;
    if now.len() != count || !now.iter().any(|name| name == "G") {
        return Err(format!("f1 to G: {now:?}"));
    }
    // A folder does not go into itself, however its name is written.
    let driver = ExFatFsDriver::new(fs);
    for (from, to) in [("/FULL", "/FULL/x"), ("/FULL", "/full/x"), ("/full", "/FULL/Full")] {
        match Filesystem::rename(&driver, from, to) {
            Err(FsError::InvalidPath) => {}
            other => return Err(format!("{from} to {to}: {other:?}")),
        }
    }
    Filesystem::rename(&driver, "/full", "/Fuller").map_err(|e| format!("full to Fuller: {e:?}"))?;
    let fs = driver.lock_inner();
    same(&fs, full, "inside", 4)?;
    if !names(&fs, root)?.iter().any(|name| name == "Fuller") {
        return Err(String::from("the folder is gone"));
    }
    Ok(())
}

pub(crate) fn test_change_case(ctx: &mut TestContext) {
    crate::drivers::storage::blockdev::mark_removable(DISK);
    crate::drivers::storage::register_device_io(DISK, read, write);
    let result = change_case();
    if let Err(error) = &result {
        crate::serial_println!("    change of case: {}", error);
    }
    crate::drivers::storage::unregister_device_io(DISK);
    *MEDIUM.lock() = Disk { stored: Vec::new(), log: Vec::new(), flushes: 0 };
    ctx.expect_true(result.is_ok(), "a file keeps its content when only the case of its name changes");
}

pub(crate) fn test(ctx: &mut TestContext) {
    if !crate::fs::blockcache::is_ready() { crate::fs::blockcache::init(); }
    crate::drivers::storage::blockdev::mark_removable(DISK);
    crate::drivers::storage::register_device_io(DISK, read, write);
    let before = TORN.load(AtomicOrdering::Relaxed);
    let mut failed = 0;
    // ANYOS_KUNIT_SEED extends the search without making every run longer.
    let first = option_env!("ANYOS_KUNIT_SEED").and_then(|s| s.parse().ok()).unwrap_or(1u64);
    let count = option_env!("ANYOS_KUNIT_ROUNDS").and_then(|s| s.parse().ok()).unwrap_or(1500u64);
    let search = (first..first + count).chain([5018, 6318, 7852, 10364, 10606, 18054])
        .map(|seed| {
            let lengths = if seed % 2 == 0 { Names::RandomLong } else { Names::Short };
            (seed, seed / 4 + 1, seed % 4 < 2, lengths)
        });
    // Replay the reported object numbers independently of the search range.
    let short = [
        (818, 2), (818, 5), (818, 8), (1762, 5285), (3047, 9139), (3047, 9140),
        (4223, 12667), (4566, 13696), (4566, 13697), (4566, 9130), (4566, 9131),
        (6498, 19493), (6498, 12994), (6498, 12995), (12801, 25600), (12801, 25601),
        (15991, 31980), (15991, 31981),
    ].into_iter().map(|(seed, variant)| (seed, variant, true, Names::Short));
    let long = [
        (1198, 2395), (3114, 6226), (3114, 6227), (6318, 12635), (13844, 27686),
        (15119, 30236), (15119, 30237), (20959, 41916), (24752, 49502),
        (24752, 49503), (29174, 58346),
    ].into_iter().map(|(seed, variant)| (seed, variant, true, Names::AlternatingLong));
    let aligned = [(3114, 6226), (3114, 6227), (29174, 58346)]
        .into_iter().map(|(seed, variant)| (seed, variant, false, Names::AlternatingLong));
    for (seed, variant, across, lengths) in short.chain(long).chain(aligned).chain(search) {
        if let Err(e) = round(seed, variant, across, lengths) {
            crate::serial_println!(
                "    hard links, seed {}, variant {}, across {}, names {:?}: {}",
                seed, variant, across, lengths, e
            );
            failed += 1;
            if failed == 200 { break; }
        }
    }
    NUMBER.store(0, AtomicOrdering::Relaxed);
    let torn = TORN.load(AtomicOrdering::Relaxed) - before;
    crate::serial_println!("    hard links: {} half-stored names repaired", torn);
    crate::drivers::storage::unregister_device_io(DISK);
    *MEDIUM.lock() = Disk { stored: Vec::new(), log: Vec::new(), flushes: 0 };
    ctx.expect_eq(failed, 0, "files survive interrupted writes");
    ctx.expect_true(torn > 0, "the test covers names across two sectors");
    super::order::ACROSS_SECTORS.store(false, core::sync::atomic::Ordering::Relaxed);
}

/// Another system lets an entry set continue in the next cluster (#2286).
fn across_clusters() -> Result<(), FsError> {
    const CLUSTER: usize = 4096;
    format();
    let mut fs = ExFatFs::new(DISK as u32, 0)?;
    let dir = fs.create_dir(fs.root_cluster, "d")?;
    for name in ["change", "mode", "rename", "Case", "replace", "delete", "link"] {
        // 42 sets of three entries leave two unused ones in a cluster.
        while fs.read_dir(dir)?.len() < 42 {
            let filler = format!("file{}", fs.read_dir(dir)?.len());
            fs.create_file(dir, &filler)?;
        }
        fs.create_file(dir, name)?;
        let next = fs.next_cluster(dir).ok_or(FsError::NotFound)?;
        let (mut a, mut b) = (vec![0u8; CLUSTER], vec![0u8; CLUSTER]);
        fs.read_cluster(dir, &mut a)?;
        fs.read_cluster(next, &mut b)?;
        let set: Vec<u8> = b[..96].to_vec();
        a[CLUSTER - 64..].copy_from_slice(&set[..64]);
        b[..32].copy_from_slice(&set[64..]);
        b[32..96].fill(0);
        fs.write_cluster(dir, &a)?;
        fs.write_cluster(next, &b)?;
        fs.flush_metadata()?;
        drop(fs);
        crate::fs::blockcache::writeback_flush(DISK);
        store(|| true);
        crate::fs::blockcache::invalidate_disk(DISK);
        fs = ExFatFs::new(DISK as u32, 0)?;
        let mut last = name;
        match name {
            "change" => {
                let (inode, size) = fs.write_file(0, 0, &content(1), 0)?;
                fs.update_entry(dir, name, size, inode)?;
                fs.dir_cache_clear_dir(dir);
                let (inode, _, size, ..) = fs.lookup_in_dir(dir, name)?;
                let mut data = vec![0; size as usize];
                fs.read_file(inode, 0, &mut data)?;
                if data != content(1) { return Err(FsError::IoError); }
            }
            "mode" => {
                fs.set_mode("d/mode", 0xF11)?;
                fs.dir_cache_clear_dir(dir);
                if fs.get_permissions("d/mode")?.2 != 0xF11 { return Err(FsError::PermissionDenied); }
            }
            "rename" => {
                last = "renamed";
                fs.rename_entry(dir, name, dir, last)?;
            }
            "Case" => {
                last = "cASE";
                fs.rename_entry(dir, name, dir, last)?;
                fs.dir_cache_clear_dir(dir);
                if !fs.read_dir(dir)?.iter().any(|e| e.name == last) { return Err(FsError::NotFound); }
            }
            "replace" => {
                fs.create_file(fs.root_cluster, "new")?;
                let (inode, size) = fs.write_file(0, 0, &content(2), 0)?;
                fs.update_entry(fs.root_cluster, "new", size, inode)?;
                fs.rename_entry(fs.root_cluster, "new", dir, name)?;
                fs.dir_cache_clear_dir(dir);
                if fs.lookup_in_dir(dir, name)?.2 != size { return Err(FsError::IoError); }
            }
            "link" => {
                fs.move_to_store(dir, name)?;
                fs.add_name(dir, name, fs.root_cluster, "second")?;
                fs.link_barrier()?;
            }
            _ => {}
        }
        fs.delete_file(dir, last)?;
        fs.dir_cache_clear_dir(dir);
        // The name is gone at once. Its rest waits until the medium knows.
        fs.read_cluster(dir, &mut a)?;
        fs.read_cluster(next, &mut b)?;
        if a[CLUSTER - 64] & 0x80 != 0 || b[0] & 0x80 == 0 || !fs.has_freed() { return Err(FsError::Busy); }
        fs.finish()?;
        // Nothing of the set may remain, in either cluster.
        fs.read_cluster(dir, &mut a)?;
        fs.read_cluster(next, &mut b)?;
        if a[CLUSTER - 64] & 0x80 != 0 || a[CLUSTER - 32] & 0x80 != 0 || b[0] & 0x80 != 0
            || fs.read_dir(dir)?.len() != 42
        {
            return Err(FsError::AlreadyExists);
        }
        fs.write_cluster(next, &vec![0u8; CLUSTER])?;
        a[CLUSTER - 64..].fill(0);
        fs.write_cluster(dir, &a)?;
        fs.dir_cache_clear_dir(dir);
    }
    Ok(())
}

/// The rest of a removed long name waits. Meanwhile its sector gets other
/// names, or its folder is deleted and the clusters go to a file.
fn waiting_rest() -> Result<(), FsError> {
    format();
    let mut fs = ExFatFs::new(DISK as u32, 0)?;
    let root = fs.root_cluster;
    let long = "x".repeat(230);
    let dir = fs.create_dir(root, "d")?;
    fs.create_file(dir, &long)?;
    fs.delete_file(dir, &long)?;
    let names: Vec<String> = (0..60).map(|i| format!("file{i}")).collect();
    for name in &names { fs.create_file(dir, name)?; }
    let used = |fs: &ExFatFs| -> Result<usize, FsError> {
        Ok(fs.read_dir_raw(dir)?.chunks(32).filter(|entry| entry[0] & 0x80 != 0).count())
    };
    let before = used(&fs)?;
    if before == names.len() * 3 { return Err(FsError::Busy); }
    fs.finish()?;
    fs.dir_cache_clear_dir(dir);
    if used(&fs)? != names.len() * 3 { return Err(FsError::AlreadyExists); }
    for name in &names { fs.lookup_in_dir(dir, name)?; }

    for _ in 0..4 {
        let gone = fs.create_dir(root, "gone")?;
        fs.create_file(gone, &long)?;
        fs.link_barrier()?;
        fs.delete_file(gone, &long)?;
        fs.delete_file(root, "gone")?;
        // All clusters, so that the one of the folder is among them.
        let data = vec![0xc1u8; fs.free_clusters as usize * 4096];
        fs.create_file(root, "all")?;
        let (inode, size) = fs.write_file(0, 0, &data, 0)?;
        fs.update_entry(root, "all", size, inode)?;
        if fs.is_cluster_free_idx(gone - 2) { return Err(FsError::NoSpace); }
        fs.finish()?;
        let mut stored = vec![0u8; data.len()];
        if fs.read_file(inode, 0, &mut stored)? != data.len() || stored != data { return Err(FsError::IoError); }
        fs.delete_file(root, "all")?;
        fs.finish()?;
    }

    // The power fails while the rest waits. The folder still counts as empty.
    let left = fs.create_dir(root, "left")?;
    fs.create_file(left, &long)?;
    fs.link_barrier()?;
    fs.delete_file(left, &long)?;
    crate::fs::blockcache::writeback_flush(DISK);
    store(|| true);
    drop(fs);
    crate::fs::blockcache::invalidate_disk(DISK);
    let mut fs = ExFatFs::new(DISK as u32, 0)?;
    if !fs.read_dir_raw(left)?.chunks(32).any(|entry| entry[0] == 0xc1) { return Err(FsError::Busy); }
    if !fs.read_dir(left)?.is_empty() { return Err(FsError::AlreadyExists); }
    fs.delete_file(root, "left")
}

pub(crate) fn crossing(ctx: &mut TestContext) {
    super::order::ACROSS_SECTORS.store(true, core::sync::atomic::Ordering::Relaxed);
    crate::drivers::storage::blockdev::mark_removable(DISK);
    crate::drivers::storage::register_device_io(DISK, read, write);
    let result = across_clusters();
    if let Err(e) = &result { crate::serial_println!("    entry set across clusters: {:?}", e); }
    let rest = waiting_rest();
    if let Err(e) = &rest { crate::serial_println!("    rest of a removed name: {:?}", e); }
    crate::drivers::storage::unregister_device_io(DISK);
    *MEDIUM.lock() = Disk { stored: Vec::new(), log: Vec::new(), flushes: 0 };
    ctx.expect_true(result.is_ok(), "change, rename, link and delete such a file");
    ctx.expect_true(rest.is_ok(), "the rest of a removed name touches nothing else");
    super::order::ACROSS_SECTORS.store(false, core::sync::atomic::Ordering::Relaxed);
}
