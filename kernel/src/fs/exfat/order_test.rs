//! Loss of power while files are written, cut and deleted. Free clusters hold
//! a pattern that stands for the content of deleted files.
use super::links_test::{format, read, store, write, Random, DISK, MEDIUM};
use super::*;
use crate::kunit::TestContext;
use alloc::format;

const CLUSTER: usize = 4096;
const OLD: u8 = 0xee;

/// Every byte tells the file and the place.
fn piece(file: usize, range: core::ops::Range<usize>) -> Vec<u8> {
    range.map(|i| ((i * 7 + file * 31 + (i >> 9)) % 233) as u8).collect()
}

struct File {
    dir: u32,
    name: String,
    id: usize,
    size: usize,
}

/// All files and folders below `dir`. Checks chains, sizes and content.
fn walk(fs: &ExFatFs, dir: u32, used: &mut BTreeSet<u32>, found: &mut Vec<(String, usize)>) -> Result<(), String> {
    let mut take = |fs: &ExFatFs, first: u32, count: Option<usize>, name: &str| -> Result<(), String> {
        let (mut at, mut n) = (Some(first).filter(|&c| c >= 2), 0);
        while let Some(cluster) = at {
            if fs.is_cluster_free_idx(cluster - 2) { return Err(format!("{name}: cluster {cluster} is free")); }
            if !used.insert(cluster) { return Err(format!("{name}: cluster {cluster} is used twice")); }
            n += 1;
            at = fs.next_cluster(cluster).filter(|_| count != Some(n));
        }
        if count.is_some_and(|count| count != n) { return Err(format!("{name}: {n} clusters of {count:?}")); }
        Ok(())
    };
    let entries = fs.read_dir(dir).map_err(|e| format!("folder {dir}: {e:?}"))?;
    let mut folders = Vec::new();
    for entry in entries {
        let (inode, _, size, ..) = fs.lookup_in_dir(dir, &entry.name).map_err(|e| format!("{}: {e:?}", entry.name))?;
        let first = decode_inode(inode).0;
        if entry.file_type == FileType::Directory {
            // A longer chain than the size is harmless.
            take(fs, first, None, &entry.name)?;
            folders.push(first);
            continue;
        }
        let Some(id) = entry.name.strip_prefix('f').and_then(|n| n.split('-').next()?.parse().ok()) else {
            return Err(format!("{:?} was never made", entry.name));
        };
        let size = size as usize;
        take(fs, first, Some(size.div_ceil(CLUSTER)), &entry.name)?;
        let mut data = vec![0; size];
        let n = fs.read_file(inode, 0, &mut data).map_err(|e| format!("{}: {e:?}", entry.name))?;
        if n != size { return Err(format!("{}: {n} of {size} bytes", entry.name)); }
        let wanted = piece(id, 0..size);
        if let Some(at) = (0..size).find(|&i| data[i] != wanted[i]) {
            let what = if data[at] == OLD { "old" } else { "foreign" };
            return Err(format!("{}: {what} content at {at} of {size}", entry.name));
        }
        found.push((entry.name, size));
    }
    folders.into_iter().try_for_each(|folder| walk(fs, folder, used, found))
}

fn check(fs: &ExFatFs) -> Result<(usize, Vec<(String, usize)>), String> {
    let (mut used, mut found) = (BTreeSet::new(), Vec::new());
    walk(fs, fs.root_cluster, &mut used, &mut found)?;
    Ok((used.len(), found))
}

fn change(fs: &mut ExFatFs, random: &mut Random, dirs: &mut Vec<u32>, files: &mut Vec<File>, next: &mut usize)
    -> Result<(), FsError>
{
    match random.below(12) {
        0..=3 => {
            let dir = dirs[random.below(dirs.len())];
            // Long names let folders grow often.
            let length = if random.below(2) == 0 { 200 } else { random.below(40) };
            let file = File { dir, name: format!("f{next}-{}", "x".repeat(length)), id: *next, size: 0 };
            *next += 1;
            fs.create_file(dir, &file.name)?;
            files.push(file);
        }
        4..=6 if !files.is_empty() => {
            let at = random.below(files.len());
            let file = &mut files[at];
            let more = 1 + random.below(20_000);
            let inode = fs.lookup_in_dir(file.dir, &file.name)?.0;
            let data = piece(file.id, file.size..file.size + more);
            let (inode, size) = fs.write_file(inode, file.size as u64, &data, file.size as u64)?;
            fs.update_entry(file.dir, &file.name, size, decode_inode(inode).0)?;
            file.size += more;
        }
        7 | 8 if !files.is_empty() => {
            let file = files.swap_remove(random.below(files.len()));
            fs.delete_file(file.dir, &file.name)?;
        }
        9 if !files.is_empty() => {
            let at = random.below(files.len());
            let file = &mut files[at];
            let size = if random.below(2) == 0 { 0 } else { random.below(file.size + 1) };
            fs.truncate_file_to(file.dir, &file.name, size as u64)?;
            file.size = size;
        }
        10 if dirs.len() < 6 => {
            let parent = dirs[random.below(dirs.len())];
            let dir = fs.create_dir(parent, &format!("d{next}"))?;
            *next += 1;
            dirs.push(dir);
        }
        _ => if random.below(3) == 0 {
            fs.flush_metadata()?;
            crate::fs::blockcache::writeback_flush(DISK);
        }
    }
    Ok(())
}

/// Free clusters keep the chains of deleted files, as other systems do it.
fn leave_old_chains() {
    let mut disk = MEDIUM.lock();
    let number = |at: usize| u32::from_le_bytes(disk.stored[at..at + 4].try_into().unwrap()) as usize;
    let (fat, count) = (number(80) * 512, number(92));
    for cluster in 2..count + 2 {
        let at = fat + cluster * 4;
        if disk.stored[at..at + 4] == [0; 4] {
            let next = 2 + (cluster * 5 + 3) % count;
            disk.stored[at..at + 4].copy_from_slice(&(next as u32).to_le_bytes());
        }
    }
}

fn round(seed: u64) -> Result<(), String> {
    let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let fail = |e: FsError| format!("{e:?}");
    format();
    MEDIUM.lock().stored[(super::links_test::HEAP as usize + 16) * 512..].fill(OLD);
    if seed % 2 == 0 { leave_old_chains(); }
    let mut fs = ExFatFs::new(DISK as u32, 0).map_err(fail)?;
    let (mut dirs, mut files, mut next) = (vec![fs.root_cluster], Vec::new(), 0);
    let mut synced: Vec<(String, usize)> = Vec::new();
    for life in 0..3 {
        for _ in 0..20 + random.below(60) {
            match change(&mut fs, &mut random, &mut dirs, &mut files, &mut next) {
                Ok(()) => {}
                // The files can take more than the volume has.
                Err(FsError::NoSpace) => {
                    if fs.has_freed() && fs.make_room() { return Err(String::from("full with free clusters")); }
                    break;
                }
                Err(e) => return Err(format!("life {life}: {e:?}")),
            }
        }
        let clean = random.below(4) == 0;
        if clean {
            fs.make_room();
            fs.link_barrier().map_err(fail)?;
            synced = files.iter().map(|file| (file.name.clone(), file.size)).collect();
        } else {
            if random.below(2) == 0 { fs.flush_metadata().map_err(fail)?; }
            crate::fs::blockcache::writeback_flush(DISK);
            let share = random.below(9);
            store(|| random.below(8) < share);
        }
        drop(fs);
        crate::fs::blockcache::invalidate_disk(DISK);
        fs = ExFatFs::new(DISK as u32, 0).map_err(fail)?;
        let (used, mut found) = check(&fs).map_err(|e| format!("life {life}, clean {clean}: {e}"))?;
        if clean {
            found.sort();
            synced.sort();
            if found != synced { return Err(format!("life {life}: other files after a clean end")); }
            // The bitmap has one cluster. A loss of power before may have left
            // some allocated that nothing uses.
            let free = fs.free_clusters as usize;
            let root = fs.dir_cluster_chain(fs.root_cluster).map_err(fail)?.len();
            if life == 0 && free + used + root + 1 != fs.cluster_count as usize {
                return Err(format!("{free} free and {used} used clusters"));
            }
        }
        // Go on with what is there.
        dirs = vec![fs.root_cluster];
        files.clear();
        collect(&fs, fs.root_cluster, &mut dirs, &mut files).map_err(fail)?;
    }
    Ok(())
}

fn collect(fs: &ExFatFs, dir: u32, dirs: &mut Vec<u32>, files: &mut Vec<File>) -> Result<(), FsError> {
    for entry in fs.read_dir(dir)? {
        let (inode, _, size, ..) = fs.lookup_in_dir(dir, &entry.name)?;
        if entry.file_type == FileType::Directory {
            dirs.push(decode_inode(inode).0);
            collect(fs, decode_inode(inode).0, dirs, files)?;
        } else if let Some(id) = entry.name[1..].split('-').next().and_then(|n| n.parse().ok()) {
            files.push(File { dir, name: entry.name, id, size: size as usize });
        }
    }
    Ok(())
}

/// Replace a file in one directory sector, with and without existing FAT
/// links. Lose power before writeback, or keep none or just the directory
/// sector since the last drive flush.
fn replacement(cut: usize, contiguous: bool) -> Result<bool, FsError> {
    format();
    let mut fs = ExFatFs::new(DISK as u32, 0)?;
    let dir = fs.root_cluster;
    let old = fs.alloc_cluster()?;
    fs.write_cluster(old, &piece(1, 0..CLUSTER))?;
    fs.create_entry(dir, "live", false, old, CLUSTER as u64, false)?;
    let first = fs.alloc_cluster()?;
    let last = fs.alloc_cluster()?;
    if last != first + 1 { return Ok(false); }
    for (i, cluster) in [first, last].into_iter().enumerate() {
        fs.write_cluster(cluster, &piece(2, i * CLUSTER..(i + 1) * CLUSTER))?;
        if contiguous { fs.write_fat_entry(cluster, EXFAT_FREE)?; }
    }
    if !contiguous { fs.write_fat_entry(first, last)?; }
    fs.create_entry(dir, "temp", false, first, (2 * CLUSTER) as u64, contiguous)?;
    fs.link_barrier()?;
    let flushes = MEDIUM.lock().flushes;
    fs.rename_entry(dir, "temp", dir, "live")?;
    if !contiguous && MEDIUM.lock().flushes != flushes { return Ok(false); }
    fs.flush_metadata()?;
    if cut != 0 && !crate::fs::blockcache::writeback_flush_checked(DISK).1 { return Ok(false); }
    // A drive can persist the new name and lose any pending FAT writes.
    let sector = fs.cluster_to_lba(dir)?;
    MEDIUM.lock().log.retain(|(at, _)| *at == sector);
    store(|| cut == 2);
    drop(fs);
    crate::fs::blockcache::invalidate_disk(DISK);

    let fs = ExFatFs::new(DISK as u32, 0)?;
    let (inode, _, size, ..) = fs.lookup_in_dir(dir, "live")?;
    // After writeback the FAT must survive even if the drive loses the
    // pending directory sector. Only the last cut keeps that sector.
    if fs.next_cluster(first) != Some(last) { return Ok(false); }
    let replaced = cut == 2;
    let temp = fs.lookup_in_dir(dir, "temp");
    if replaced {
        if !matches!(temp, Err(FsError::NotFound)) || decode_inode(inode) != (first, false) {
            return Ok(false);
        }
    } else if decode_inode(inode).0 != old || fs.is_cluster_free_idx(old - 2)
        || decode_inode(temp?.0) != (first, contiguous) {
        return Ok(false);
    }
    let id = if replaced { 2 } else { 1 };
    let mut data = vec![0; id * CLUSTER];
    Ok(!fs.is_cluster_free_idx(first - 2) && !fs.is_cluster_free_idx(last - 2)
        && size == data.len() as u64 && fs.read_file(inode, 0, &mut data)? == data.len()
        && data == piece(id, 0..data.len()))
}

pub(crate) fn test(ctx: &mut TestContext) {
    if !crate::fs::blockcache::is_ready() { crate::fs::blockcache::init(); }
    crate::drivers::storage::blockdev::mark_removable(DISK);
    crate::drivers::storage::register_device_io(DISK, read, write);
    for cut in 0..3 {
        ctx.expect_true(replacement(cut, false).unwrap_or(false), "single-sector replacement needs no flush");
        ctx.expect_true(replacement(cut, true).unwrap_or(false), "the FAT precedes the replacement");
    }
    let mut failed = 0;
    let first = option_env!("ANYOS_KUNIT_SEED").and_then(|s| s.parse().ok()).unwrap_or(1u64);
    for seed in first..first + 600 {
        if let Err(e) = round(seed) {
            crate::serial_println!("    order of writes, seed {}: {}", seed, e);
            failed += 1;
            if failed == 10 { break; }
        }
    }
    crate::drivers::storage::unregister_device_io(DISK);
    *MEDIUM.lock() = super::links_test::Disk { stored: Vec::new(), log: Vec::new(), flushes: 0 };
    ctx.expect_eq(failed, 0, "no file has old content or a broken chain after a loss of power");
}
