//! Many renames in a row, and the power fails at any write, also during the
//! repair. Afterwards every file has one name and its own clusters.
use super::links_test::{after_power_failure, content, format, read, restart_with, write, Disk, Random, DISK, FAT, MEDIUM};
use super::*;
use crate::kunit::TestContext;
use crate::sync::spinlock::Spinlock;
use alloc::format;
use core::sync::atomic::{AtomicBool, AtomicUsize};

/// Without notes, as in older versions.
pub(super) static WITHOUT: AtomicBool = AtomicBool::new(false);
/// Writes until the power fails.
static UNTIL: AtomicUsize = AtomicUsize::new(usize::MAX);
/// Every write reports an error.
static FAILING: AtomicBool = AtomicBool::new(false);
static REFUSED: AtomicUsize = AtomicUsize::new(0);
static CUT: Spinlock<Option<Vec<u8>>> = Spinlock::new(None);

static UNREADABLE: AtomicUsize = AtomicUsize::new(usize::MAX);

fn checked_read(id: u8, lba: u32, count: u32, out: &mut [u8]) -> bool {
    let bad = UNREADABLE.load(AtomicOrdering::Relaxed);
    !(lba as usize..lba as usize + count as usize).contains(&bad) && read(id, lba, count, out)
}

const FILES: usize = 9;
/// From here on files are only created on the way.
const LATER: usize = 6;

/// The state of the medium at one of the writes is kept for later.
fn cutting_write(disk: u8, lba: u32, count: u32, data: &[u8]) -> bool {
    if FAILING.load(AtomicOrdering::Relaxed) {
        REFUSED.fetch_add(1, AtomicOrdering::Relaxed);
        return false;
    }
    let done = write(disk, lba, count, data);
    // Which names of new files these sectors have.
    let names = (0..count as usize * 16).filter(|i| data[i * 32] == ENTRY_FILE)
        .map(|i| format!("{}", ExFatFs::collect_name(&data[i * 32..], 0, data[i * 32 + 1].min(((count as usize * 512 - i * 32) / 32 - 1) as u8), 12)
            .iter().map(|&u| u as u8 as char).collect::<String>())).collect::<Vec<_>>().join(" ");
    let (flushes, log) = { let disk = MEDIUM.lock(); (disk.flushes, disk.log.len()) };
    TRACE.lock().push(format!("  write {lba}+{count} cluster {} after flush {flushes}, {log} in the drive: {names}", (lba.wrapping_sub(40) / 8).wrapping_add(2)));
    let left = UNTIL.load(AtomicOrdering::Relaxed);
    if left == 0 {
        let image = after_power_failure(&mut Random(lba as u64 * 7919 + count as u64 * 31 + 1));
        *CUT.lock() = Some(image);
        TRACE.lock().push(String::from("  THE POWER FAILS"));
        UNTIL.store(usize::MAX, AtomicOrdering::Relaxed);
    } else if left != usize::MAX {
        UNTIL.store(left - 1, AtomicOrdering::Relaxed);
    }
    done
}

/// The changes of a round, for a message about its failure.
static TRACE: Spinlock<Vec<String>> = Spinlock::new(Vec::new());

fn renamed(fs: &mut ExFatFs, from: u32, old: &str, to: u32, new: &str) -> Result<(), FsError> {
    let first = fs.place(from, old).map_or(0, |place| place.found.first_cluster);
    TRACE.lock().push(format!("{from}/{old} -> {to}/{new} (cluster {first}, {} writes left)", UNTIL.load(AtomicOrdering::Relaxed) as isize));
    fs.rename_entry(from, old, to, new)
}

/// What is wrong on the medium before any repair, apart from double names.
fn look(when: &str) {
    let before = WITHOUT.swap(true, AtomicOrdering::Relaxed);
    let until = UNTIL.swap(usize::MAX, AtomicOrdering::Relaxed);
    if let Ok(fs) = mount() {
        let mut waiting = vec![(fs.root_cluster, String::new())];
        while let Some((dir, path)) = waiting.pop() {
            for entry in fs.read_dir(dir).unwrap_or_default() {
                let name = format!("{path}/{}", entry.name);
                let Ok((inode, kind, size, ..)) = fs.lookup_in_dir(dir, &entry.name) else {
                    TRACE.lock().push(format!("{when}: {name} not found"));
                    continue;
                };
                let first = decode_inode(inode).0;
                if first >= 2 && fs.is_cluster_free_idx(first - 2) {
                    TRACE.lock().push(format!("{when}: {name} cluster {first} is free, size {size}"));
                }
                if kind == FileType::Directory && path.len() < 200 { waiting.push((first, name)); continue; }
                let mut data = vec![0; size as usize];
                if fs.read_file(inode, 0, &mut data).is_err() || !data.is_empty() && !(0..FILES).any(|f| content(f) == data) {
                    TRACE.lock().push(format!("{when}: {name} cluster {first} has foreign content, size {size}"));
                }
            }
        }
    }
    crate::fs::blockcache::invalidate_disk(DISK);
    UNTIL.store(until, AtomicOrdering::Relaxed);
    WITHOUT.store(before, AtomicOrdering::Relaxed);
}

fn restart(random: &mut Random) {
    UNTIL.store(usize::MAX, AtomicOrdering::Relaxed);
    let image = CUT.lock().take();
    TRACE.lock().push(format!("restart, cut {}", image.is_some()));
    let image = image.unwrap_or_else(|| after_power_failure(random));
    crate::fs::blockcache::invalidate_disk(DISK);
    restart_with(image);
    look("before the repair");
}

fn mount() -> Result<ExFatFs, String> {
    ExFatFs::new(DISK as u32, 0).map_err(|e| format!("mount {e:?}"))
}

/// How often each file is there. Empty ones come last.
fn count(fs: &ExFatFs) -> Result<[usize; FILES + 1], String> {
    let mut seen = [0; FILES + 1];
    let mut owners: BTreeMap<u32, String> = BTreeMap::new();
    let mut waiting = vec![(fs.root_cluster, String::new())];
    while let Some((dir, path)) = waiting.pop() {
        for entry in fs.read_dir(dir).map_err(|e| format!("{path}: {e:?}"))? {
            let name = format!("{path}/{}", entry.name);
            let (inode, kind, size, ..) = fs.lookup_in_dir(dir, &entry.name).map_err(|e| format!("{name}: {e:?}"))?;
            let (first, contiguous) = decode_inode(inode);
            let mut at = first;
            for _ in 0..if first < 2 { 0 } else { size.div_ceil(4096).max(1) } {
                if let Some(other) = owners.insert(at, name.clone()) {
                    return Err(format!("{name} and {other} share cluster {at}"));
                }
                if fs.is_cluster_free_idx(at - 2) { return Err(format!("{name}: cluster {at} is free")); }
                at = if contiguous { at + 1 } else { fs.next_cluster(at).unwrap_or(0) };
            }
            if kind == FileType::Directory {
                waiting.push((first, name));
                continue;
            }
            let mut data = vec![0; size as usize];
            let n = fs.read_file(inode, 0, &mut data).map_err(|e| format!("{name}: {e:?}"))?;
            data.truncate(n);
            let file = if data.is_empty() { FILES } else {
                (0..FILES).find(|&file| content(file) == data).ok_or(format!("{name}: foreign content"))?
            };
            seen[file] += 1;
        }
    }
    Ok(seen)
}

fn round(seed: u64) -> Result<(), String> {
    let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let random = &mut random;
    let fail = |e: FsError| format!("setup {e:?}");
    format();
    CUT.lock().take();
    TRACE.lock().clear();
    let mut fs = mount()?;
    let root = fs.root_cluster;
    // (folder, name, file). A folder has its cluster instead of a file.
    let mut dirs = vec![(root, String::new(), root)];
    for i in 0..3 {
        let (parent, name) = (dirs[random.below(dirs.len())].2, format!("dir{i}{}", "d".repeat(random.below(30))));
        let cluster = fs.create_dir(parent, &name).map_err(fail)?;
        dirs.push((parent, name, cluster));
    }
    let mut files: Vec<(u32, String, usize)> = Vec::new();
    let mut names = 0;
    let mut fresh = |random: &mut Random| {
        names += 1;
        format!("n{names}{}", "z".repeat(random.below(45)))
    };
    let mut make = |fs: &mut ExFatFs, dir: u32, name: &str, file: usize| -> Result<(), FsError> {
        TRACE.lock().push(format!("create {dir}/{name}"));
        // Without the sector cache nothing orders the content of a new file.
        // This test is about renames, so it does that itself.
        let ordered = crate::fs::blockcache::is_ready();
        if !ordered { fs.link_barrier()?; }
        fs.create_file(dir, name)?;
        if file < FILES {
            let (inode, size) = fs.write_file(0, 0, &content(file), 0)?;
            if !ordered { fs.link_barrier()?; }
            fs.update_entry(dir, name, size, inode)?;
        }
        Ok(())
    };
    for file in (0..LATER).chain([FILES]) {
        let (dir, name) = (dirs[random.below(dirs.len())].2, fresh(random));
        make(&mut fs, dir, &name, file).map_err(fail)?;
        files.push((dir, name, file));
    }
    fs.link_barrier().map_err(fail)?;

    // Files that a rename replaced or that were deleted may be gone.
    let mut gone = [false; FILES + 1];
    gone[LATER..FILES].fill(true);
    let mut later = LATER;
    UNTIL.store(random.below(90), AtomicOrdering::Relaxed);
    for _ in 0..3 + random.below(10) {
        let result = match random.below(12) {
            // Two files swap their names.
            0 | 1 => {
                let (a, b) = (random.below(files.len()), random.below(files.len()));
                if a == b { continue; }
                let (x, y, helper) = (files[a].clone(), files[b].clone(), fresh(random));
                (files[a].0, files[a].1) = (y.0, y.1.clone());
                (files[b].0, files[b].1) = (x.0, x.1.clone());
                renamed(&mut fs, x.0, &x.1, root, &helper)
                    .and_then(|()| renamed(&mut fs, y.0, &y.1, x.0, &x.1))
                    .and_then(|()| renamed(&mut fs, root, &helper, y.0, &y.1))
            }
            // Save like a program does.
            2 | 3 => {
                let (a, b) = (random.below(files.len()), random.below(files.len()));
                if a == b { continue; }
                let (x, y) = (files[a].clone(), files[b].clone());
                gone[y.2] = true;
                files[b].2 = x.2;
                files.remove(a);
                renamed(&mut fs, x.0, &x.1, y.0, &y.1)
            }
            4 if files.len() > 3 => {
                let (dir, name, file) = files.remove(random.below(files.len()));
                gone[file] = true;
                TRACE.lock().push(format!("delete {dir}/{name}"));
                fs.delete_file(dir, &name)
            }
            5 if later < FILES => {
                let (dir, name) = (dirs[random.below(dirs.len())].2, fresh(random));
                files.push((dir, name.clone(), later));
                later += 1;
                make(&mut fs, dir, &name, later - 1)
            }
            // A folder without folders in it, so that none ends up in itself
            6 | 7 => {
                let leaf = 1 + random.below(3);
                if dirs.iter().any(|dir| dir.0 == dirs[leaf].2) { continue; }
                let (mut to, name) = (dirs[random.below(4)].2, fresh(random));
                if to == dirs[leaf].2 { to = root; }
                let old = dirs[leaf].clone();
                (dirs[leaf].0, dirs[leaf].1) = (to, name.clone());
                renamed(&mut fs, old.0, &old.1, to, &name)
            }
            // An empty folder goes, and its cluster becomes something else.
            // Nothing orders a new folder without the sector cache.
            8 if later < FILES && crate::fs::blockcache::is_ready() => {
                let (dir, name) = (fs.create_dir(root, "short"), fresh(random));
                let dir = dir.map_err(fail)?;
                let at = random.below(files.len());
                let old = files[at].clone();
                let result = renamed(&mut fs, old.0, &old.1, dir, &name)
                    .and_then(|()| renamed(&mut fs, dir, &name, old.0, &old.1))
                    .and_then(|()| fs.delete_file(root, "short"));
                files.push((root, format!("reuse{later}"), later));
                later += 1;
                result.and_then(|()| make(&mut fs, root, &format!("reuse{}", later - 1), later - 1))
            }
            _ => {
                let at = random.below(files.len());
                let (to, name) = (dirs[random.below(dirs.len())].2, fresh(random));
                let old = files[at].clone();
                (files[at].0, files[at].1) = (to, name.clone());
                let mut result = renamed(&mut fs, old.0, &old.1, to, &name);
                // Often again at once, within the same entries.
                if result.is_ok() && random.below(2) == 0 {
                    files[at].1 = name.replacen('n', "m", 1);
                    result = renamed(&mut fs, to, &name, to, &files[at].1);
                }
                result
            }
        };
        result.map_err(|e| format!("change {e:?}"))?;
        if random.below(6) == 0 { TRACE.lock().push(String::from("barrier")); fs.link_barrier().map_err(fail)?; }
    }
    drop(fs);
    restart(random);
    // The power fails again during the repair.
    for _ in 0..random.below(3) {
        UNTIL.store(random.below(12), AtomicOrdering::Relaxed);
        drop(mount()?);
        restart(random);
    }
    let fs = mount()?;
    TRACE.lock().push(String::from("last start"));
    let seen = count(&fs)?;
    for file in 0..FILES {
        if seen[file] > 1 || seen[file] == 0 && !gone[file] {
            return Err(format!("file {file} is there {} times", seen[file]));
        }
    }
    if seen[FILES] == 0 && !gone[FILES] { return Err("the empty file is gone".into()); }
    // Nothing is left to do, and what the last start wrote is complete.
    drop(fs);
    crate::fs::blockcache::invalidate_disk(DISK);
    count(&mount()?).and_then(|again| if again == seen { Ok(()) } else { Err("another start changes it".into()) })
}

/// Reject every device write during mount, including cache writeback.
fn mount_refusing_writes() -> (Result<ExFatFs, String>, usize) {
    REFUSED.store(0, AtomicOrdering::Relaxed);
    FAILING.store(true, AtomicOrdering::Relaxed);
    let fs = mount();
    crate::fs::blockcache::invalidate_disk(DISK);
    FAILING.store(false, AtomicOrdering::Relaxed);
    (fs, REFUSED.load(AtomicOrdering::Relaxed))
}

/// The repair fails, mount refuses access, and the next start still completes
/// the first rename. Returns how many states had two names.
fn failed_repair(gapless: bool) -> Result<u32, String> {
    let fail = |e: FsError| format!("failed repair: {e:?}");
    let mut tested = 0;
    for writes in 0..128 {
        format();
        if gapless {
            // FAT immediately follows the boot area and reaches the heap.
            let mut disk = MEDIUM.lock();
            let image = &mut disk.stored;
            image.copy_within(32 * 512..36 * 512, 24 * 512);
            image[28 * 512..40 * 512].fill(0);
            image[80..84].copy_from_slice(&24u32.to_le_bytes());
            image[84..88].copy_from_slice(&16u32.to_le_bytes());
        }
        CUT.lock().take();
        crate::fs::blockcache::invalidate_disk(DISK);
        let mut fs = mount()?;
        let root = fs.root_cluster;
        let dir = fs.create_dir(root, "d").map_err(fail)?;
        for (file, name) in ["a", "b", "c"].into_iter().enumerate() {
            fs.create_file(root, name).map_err(fail)?;
            let (inode, size) = fs.write_file(0, 0, &content(file), 0).map_err(fail)?;
            fs.link_barrier().map_err(fail)?;
            fs.update_entry(root, name, size, inode).map_err(fail)?;
        }
        fs.link_barrier().map_err(fail)?;
        UNTIL.store(writes, AtomicOrdering::Relaxed);
        fs.rename_entry(root, "a", dir, "x").and_then(|()| fs.link_barrier()).map_err(fail)?;
        UNTIL.store(usize::MAX, AtomicOrdering::Relaxed);
        drop(fs);
        let Some(image) = CUT.lock().take() else { break };
        crate::fs::blockcache::invalidate_disk(DISK);
        restart_with(image);

        WITHOUT.store(true, AtomicOrdering::Relaxed);
        let both = mount().map(|fs| fs.lookup_in_dir(root, "a").is_ok() && fs.lookup_in_dir(dir, "x").is_ok());
        WITHOUT.store(false, AtomicOrdering::Relaxed);
        crate::fs::blockcache::invalidate_disk(DISK);
        if !both? {
            // Includes interruptions during first use of the internal file.
            if count(&mount()?)?[..3] != [1; 3] {
                return Err(format!("lost a file at write {writes}"));
            }
            continue;
        }

        tested += 1;
        // A second boot with writes refused must still find the pending
        // repair. An unrelated mount failure would not exercise the write.
        for attempt in 1..=2 {
            let (mounted, refused) = mount_refusing_writes();
            if mounted.is_ok() || refused == 0 {
                return Err(format!("mount refusing writes {attempt} after {writes} writes: {refused} refusals"));
            }
        }
        let fs = mount()?;
        let seen = count(&fs).map_err(|e| format!("failed repair after {writes} writes: {e}"))?;
        if seen[..3] != [1; 3] { return Err(format!("failed repair after {writes} writes: {seen:?}")); }
        drop(fs);
        crate::fs::blockcache::invalidate_disk(DISK);

        // A completed repair must survive loss of the cache. With the
        // device refusing writes again, the destination must now be readable.
        let (mounted, refused) = mount_refusing_writes();
        let fs = mounted?;
        if refused != 0 || !matches!(fs.lookup_in_dir(root, "a"), Err(FsError::NotFound))
            || fs.lookup_in_dir(dir, "x").is_err() || count(&fs)?[..3] != [1; 3] {
            return Err(format!("repair not durable after {writes} writes, {refused} refusals"));
        }
    }
    Ok(tested)
}

/// Recording the hard link change also publishes pending folder sizes.
/// Replacing a neighbour must not restore the folder's old entry.
fn replace_beside_growth() -> Result<bool, FsError> {
    format();
    let mut fs = ExFatFs::new(DISK as u32, 0)?;
    let root = fs.root_cluster;
    let dir = fs.create_dir(root, "d")?;
    for (name, file) in [("source", 1), ("target", 2)] {
        fs.create_file(root, name)?;
        let (inode, size) = fs.write_file(0, 0, &content(file), 0)?;
        fs.update_entry(root, name, size, inode)?;
    }
    fs.move_to_store(root, "source")?;
    fs.add_name(root, "source", root, "other")?;
    fs.settle_links()?;
    fs.link_barrier()?;
    drop(fs);
    crate::fs::blockcache::invalidate_disk(DISK);

    let mut fs = ExFatFs::new(DISK as u32, 0)?;
    fs.lookup("/d")?;
    let mut count = 0;
    while !fs.has_growth() && count < 200 {
        fs.create_file(dir, &format!("f{count}"))?;
        count += 1;
    }
    if !fs.has_growth() { return Ok(false); }
    fs.rename_entry(root, "source", root, "target")?;
    fs.link_barrier()?;
    drop(fs);
    crate::fs::blockcache::invalidate_disk(DISK);

    let fs = ExFatFs::new(DISK as u32, 0)?;
    let chain = fs.dir_cluster_chain(dir)?.len() as u64 * fs.cluster_size() as u64;
    let stored = fs.place(root, "d")?.found.data_length;
    crate::serial_println!("    beside replaced hard link: folder has {} of {} bytes", stored, chain);
    let (inode, size, id) = super::links_test::inode_of(&fs, root, "target")?;
    let mut data = vec![0; size as usize];
    Ok(chain > fs.cluster_size() as u64 && stored == chain && fs.read_dir(dir)?.len() == count
        && matches!(fs.lookup_in_dir(root, "source"), Err(FsError::NotFound))
        && id.is_some() && super::links_test::inode_of(&fs, root, "other")? == (inode, size, id)
        && fs.read_file(inode, 0, &mut data)? == data.len() && data == content(1))
}

fn full_store() -> Result<bool, FsError> {
    format();
    let mut fs = ExFatFs::new(DISK as u32, 0)?;
    let store = fs.link_directory()?;
    // Fill the store until the next entry would need another cluster.
    let spare = fs.alloc_cluster()?;
    fs.alloc_clusters(fs.count_free_clusters())?;
    for i in 0..128 {
        match fs.create_file(store, &format!("item{i}")) {
            Ok(()) => {}
            Err(FsError::NoSpace) => break,
            Err(e) => return Err(e),
        }
    }
    fs.free_chain(spare, false, 4096)?;
    fs.link_barrier()?;
    fs.release_freed();
    if fs.count_free_clusters() != 1 { return Ok(false); }
    let result = fs.create_note_file();
    fs.link_barrier()?;
    fs.release_freed();
    Ok(matches!(result, Err(FsError::NoSpace)) && fs.count_free_clusters() == 1)
}

/// The note sectors before the FAT are protected but the directories are
/// writable. A cross-directory move must not proceed without its note.
fn protected_notes() -> Result<bool, FsError> {
    use crate::fs::blockcache::{invalidate_disk, with_test_write_range};
    format();
    let mut fs = ExFatFs::new(DISK as u32, 0)?;
    let root = fs.root_cluster;
    let dir = fs.create_dir(root, "d")?;
    fs.create_file(root, "a")?;
    let (inode, size) = fs.write_file(0, 0, &content(1), 0)?;
    fs.update_entry(root, "a", size, inode)?;
    fs.link_barrier()?;
    drop(fs);
    invalidate_disk(DISK);
    let before = MEDIUM.lock().stored.clone();
    let sectors = (before.len() / 512) as u64;
    let blocked = with_test_write_range(DISK, FAT as u64, sectors - FAT as u64, || {
        let mut fs = ExFatFs::new(DISK as u32, 0)?;
        let result = fs.rename_entry(root, "a", dir, "b");
        fs.link_barrier()?;
        Ok::<_, FsError>(matches!(result, Err(FsError::NotSupported))
            && fs.lookup_in_dir(root, "a")?.0 == inode
            && matches!(fs.lookup_in_dir(dir, "b"), Err(FsError::NotFound)))
    })?;
    invalidate_disk(DISK);
    if !blocked || MEDIUM.lock().stored != before { return Ok(false); }

    let mut fs = ExFatFs::new(DISK as u32, 0)?;
    fs.rename_entry(root, "a", dir, "b")?;
    fs.link_barrier()?;
    drop(fs);
    invalidate_disk(DISK);
    let fs = ExFatFs::new(DISK as u32, 0)?;
    let (moved, _, length, ..) = fs.lookup_in_dir(dir, "b")?;
    let mut data = vec![0; size as usize];
    Ok(matches!(fs.lookup_in_dir(root, "a"), Err(FsError::NotFound))
        && moved == inode && length == size
        && fs.read_file(moved, 0, &mut data)? == data.len() && data == content(1))
}

/// Foreign data in the gap stays intact when the store is used instead.
fn foreign_sectors() -> Result<bool, FsError> {
    format();
    for start in (24 * 512..FAT as usize * 512).step_by(512) { MEDIUM.lock().stored[start + 40] = 0x5a; }
    let before = MEDIUM.lock().stored[24 * 512..FAT as usize * 512].to_vec();
    let mut fs = ExFatFs::new(DISK as u32, 0)?;
    let root = fs.root_cluster;
    let dir = fs.create_dir(root, "d")?;
    fs.create_file(root, "a")?;
    let (inode, size) = fs.write_file(0, 0, &content(1), 0)?;
    fs.update_entry(root, "a", size, inode)?;
    fs.rename_entry(root, "a", dir, "b")?;
    fs.link_barrier()?;
    let same = MEDIUM.lock().stored[24 * 512..FAT as usize * 512] == before[..];
    Ok(same && fs.lookup_in_dir(dir, "b").is_ok() && fs.lookup_in_dir(root, "a").is_err())
}

/// A copied store or changed volume serial must not prevent mounting.
/// A missing read of the same sector is still a real I/O error.
fn foreign_header() -> Result<bool, FsError> {
    format();
    MEDIUM.lock().stored[24 * 512..32 * 512].fill(0x5a);
    let mut fs = ExFatFs::new(DISK as u32, 0)?;
    let dir = fs.create_dir(fs.root_cluster, "folder")?;
    let header = fs.create_note_file()?[0] as usize + 6; // one 4 KiB cluster
    drop(fs);
    crate::fs::blockcache::invalidate_disk(DISK);
    UNREADABLE.store(header, AtomicOrdering::Relaxed);
    let unreadable = ExFatFs::new(DISK as u32, 0);
    UNREADABLE.store(usize::MAX, AtomicOrdering::Relaxed);
    if !matches!(unreadable, Err(FsError::IoError)) { return Ok(false); }
    // Boot-sector volume serial, then the first cluster recorded in the header.
    for byte in [100, header * 512 + 12] {
        crate::fs::blockcache::invalidate_disk(DISK);
        MEDIUM.lock().stored[byte] ^= 1;
        let mut fs = ExFatFs::new(DISK as u32, 0)?;
        let moved = fs.rename_entry(fs.root_cluster, "folder", fs.root_cluster, "a-much-longer-folder-name");
        if !matches!(fs.note_file(), Err(FsError::NotSupported))
            || !matches!(moved, Err(FsError::NotSupported))
            || fs.lookup_in_dir(fs.root_cluster, "folder")?.0 != dir {
            return Ok(false);
        }
        MEDIUM.lock().stored[byte] ^= 1;
    }
    Ok(true)
}

pub(crate) fn test(ctx: &mut TestContext) {
    crate::drivers::storage::blockdev::mark_removable(DISK);
    crate::drivers::storage::register_device_io(DISK, checked_read, cutting_write);
    let number = |text: Option<&str>, other: u64| text.and_then(|s| s.parse().ok()).unwrap_or(other);
    let first = number(option_env!("ANYOS_KUNIT_SEED"), 1);
    let rounds = number(option_env!("ANYOS_KUNIT_ROUNDS"), 1500);
    // Other tests can have started the sector cache already.
    let direct = !crate::fs::blockcache::is_ready();
    let mut results = Vec::new();
    for cached in if direct { &[false, true][..] } else { &[true][..] } {
        if *cached && direct { crate::fs::blockcache::init(); }
        let (mut wrong, mut before) = (0, 0);
        for seed in first..first + rounds {
            if let Err(e) = round(seed) {
                crate::serial_println!("    renames, cache {}, seed {}: {}", cached, seed, e);
                if wrong < 3 { for line in TRACE.lock().iter() { crate::serial_println!("      {}", line); } }
                wrong += 1;
                if wrong == 12 { break; }
            }
        }
        WITHOUT.store(true, AtomicOrdering::Relaxed);
        for seed in first..first + 400 { before += u32::from(round(seed).is_err()); }
        WITHOUT.store(false, AtomicOrdering::Relaxed);
        crate::serial_println!("    renames, cache {}: {} of {} rounds wrong, without notes {} of 400", cached, wrong, rounds, before);
        let repair = failed_repair(false);
        UNTIL.store(usize::MAX, AtomicOrdering::Relaxed);
        crate::serial_println!("    renames, cache {}: repair that fails first: {:?}", cached, repair);
        results.push((wrong, before, matches!(repair, Ok(1..))));
    }
    let file = failed_repair(true);
    crate::serial_println!("    rename repair without spare sectors: {:?}", file);
    let growth = replace_beside_growth();
    let full = full_store();
    let protected = protected_notes();
    crate::serial_println!("    protected rename sectors: {:?}", protected);
    let foreign = foreign_sectors();
    let header = foreign_header();
    UNTIL.store(usize::MAX, AtomicOrdering::Relaxed);
    CUT.lock().take();
    crate::drivers::storage::unregister_device_io(DISK);
    *MEDIUM.lock() = Disk { stored: Vec::new(), log: Vec::new(), flushes: 0 };
    for (wrong, before, repair) in results {
        ctx.expect_eq(wrong, 0, "after a loss of power every file has one name");
        ctx.expect_true(before > 0, "the test finds the fault without notes");
        ctx.expect_true(repair, "a repair that failed is done by the next start");
    }
    ctx.expect_true(matches!(growth, Ok(true)), "a hard link replaces its neighbour without shrinking a folder");
    ctx.expect_true(matches!(full, Ok(true)), "a full store returns the unused note cluster");
    ctx.expect_true(matches!(file, Ok(1..)), "a volume without gaps survives failed repair");
    ctx.expect_true(matches!(header, Ok(true)), "a foreign note header allows mounting but not reuse");
    ctx.expect_true(matches!(protected, Ok(true)), "a move needs writable rename sectors");
    ctx.expect_true(matches!(foreign, Ok(true)), "foreign data in the unused sectors stays");
}
