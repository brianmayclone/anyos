//! Directories of older images: size 0, and end markers before the last cluster.
use super::links_test::{format, read, store, write, Disk, Random, DISK, MEDIUM};
use super::*;
use crate::kunit::TestContext;
use alloc::format;

const CLUSTER: usize = 4096;

fn remount(mut fs: ExFatFs) -> Result<ExFatFs, FsError> {
    fs.link_barrier()?;
    drop(fs);
    store(|| true);
    crate::fs::blockcache::invalidate_disk(DISK);
    ExFatFs::new(DISK as u32, 0)
}

/// Offset of the entry set of a directory in the first cluster of the root.
fn set_of(data: &[u8], dir: u32) -> usize {
    (0..data.len() - 64).step_by(32)
        .find(|&at| data[at] == ENTRY_FILE && data[at + 52..at + 56] == dir.to_le_bytes())
        .unwrap()
}

fn old_directory(clusters: usize) -> Result<bool, FsError> {
    format();
    let mut fs = ExFatFs::new(DISK as u32, 0)?;
    let root = fs.root_cluster;
    let dir = fs.create_dir(root, "d")?;
    let mut count = 0;
    while fs.dir_cluster_chain(dir)?.len() < clusters {
        fs.create_file(dir, &format!("f{count}"))?;
        count += 1;
    }
    let mut data = vec![0u8; CLUSTER];
    if clusters > 1 {
        // 42 sets of three entries leave two unused ones.
        fs.read_cluster(dir, &mut data)?;
        data[CLUSTER - 64..].fill(0);
        fs.write_cluster(dir, &data)?;
    }
    fs.read_cluster(root, &mut data)?;
    let at = set_of(&data, dir);
    let set = &mut data[at..at + 96];
    set[40..48].fill(0);
    set[56..64].fill(0);
    let sum = ExFatFs::entry_set_checksum(set, 3);
    set[2..4].copy_from_slice(&sum.to_le_bytes());
    fs.write_cluster(root, &data)?;

    let mut fs = remount(fs)?;
    fs.lookup("/d")?;
    if fs.read_dir(dir)?.len() != count { return Ok(false); }
    fs.create_file(dir, "new")?;
    let fs = remount(fs)?;
    fs.read_cluster(root, &mut data)?;
    let set = &data[set_of(&data, dir)..][..96];
    let size = ((clusters * CLUSTER) as u64).to_le_bytes();
    let stored = set[40..48] == size && set[56..64] == size
        && set[2..4] == ExFatFs::entry_set_checksum(set, 3).to_le_bytes();
    fs.read_cluster(dir, &mut data)?;
    let markers = data.iter().step_by(32).any(|&kind| kind == 0);
    Ok(stored && markers == (clusters == 1) && fs.read_dir(dir)?.len() == count + 1)
}

/// The set of the directory itself continues in the next cluster.
fn grows_across_clusters() -> Result<bool, FsError> {
    format();
    let mut fs = ExFatFs::new(DISK as u32, 0)?;
    let parent = fs.create_dir(fs.root_cluster, "p")?;
    for i in 0..42 { fs.create_file(parent, &format!("f{i}"))?; }
    let dir = fs.create_dir(parent, "d")?;
    let next = fs.next_cluster(parent).ok_or(FsError::NotFound)?;
    let (mut a, mut b) = (vec![0u8; CLUSTER], vec![0u8; CLUSTER]);
    fs.read_cluster(parent, &mut a)?;
    fs.read_cluster(next, &mut b)?;
    a[CLUSTER - 64..].copy_from_slice(&b[..64]);
    b.copy_within(64..96, 0);
    b[32..96].fill(0);
    fs.write_cluster(parent, &a)?;
    fs.write_cluster(next, &b)?;
    let mut fs = remount(fs)?;
    fs.lookup("/p/d")?;
    for i in 0..60 { fs.create_file(dir, &format!("g{i}"))?; }
    let fs = remount(fs)?;
    fs.read_cluster(parent, &mut a)?;
    fs.lookup("/p/d")?;
    Ok(fs.read_dir(dir)?.len() == 60
        && a[CLUSTER - 64 + 56..] == ((2 * CLUSTER) as u64).to_le_bytes())
}

/// Cluster of the parent, of the directory, and offset of its set.
type Dir = (u32, u32, usize);

fn stored(fs: &ExFatFs, (parent, _, at): Dir) -> Result<Vec<u8>, FsError> {
    let mut data = vec![0u8; CLUSTER];
    fs.read_cluster(parent, &mut data)?;
    Ok(data[at..at + 96].to_vec())
}

fn right(set: &[u8]) -> bool {
    set[56..64] == (CLUSTER as u64).to_le_bytes() && set[40..48] == set[56..64]
        && set[2..4] == ExFatFs::entry_set_checksum(set, 3).to_le_bytes()
}

/// A tree without sizes. `lead` files move the sets across sectors.
fn unsized_tree(fs: &mut ExFatFs, lead: usize) -> Result<Vec<Dir>, FsError> {
    let mut dirs = Vec::new();
    let mut parent = fs.root_cluster;
    for level in 0..4 {
        for i in 0..lead { fs.create_file(parent, &format!("f{level}{i}"))?; }
        let mut first = 0;
        for i in 0..3 {
            let dir = fs.create_dir(parent, &format!("d{i}"))?;
            fs.create_file(dir, "content")?;
            if i == 0 { first = dir; }
            dirs.push((parent, dir, 0));
        }
        parent = first;
    }
    for (parent, dir, at) in &mut dirs {
        let mut data = vec![0u8; CLUSTER];
        fs.read_cluster(*parent, &mut data)?;
        *at = set_of(&data, *dir);
        let set = &mut data[*at..*at + 96];
        set[40..48].fill(0);
        set[56..64].fill(0);
        let sum = ExFatFs::entry_set_checksum(set, 3);
        set[2..4].copy_from_slice(&sum.to_le_bytes());
        fs.write_cluster(*parent, &data)?;
    }
    Ok(dirs)
}

/// One directory that needs it is found, and something else is changed.
fn repair_all(fs: &mut ExFatFs, dirs: &[Dir]) -> Result<(), FsError> {
    for &dir in dirs {
        if !right(&stored(fs, dir)?) {
            fs.ensure_dir_indexed(dir.0)?;
            break;
        }
    }
    fs.create_file(fs.root_cluster, "change")?;
    for _ in 0..8 { fs.flush_metadata()?; }
    Ok(())
}

/// Power fails during the repair. Everything stays readable, and the next
/// start completes it. Returns the number of half-stored sets.
fn interrupted(seed: u64) -> Result<usize, String> {
    let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let fail = |e: FsError| format!("{e:?}");
    format();
    let mut fs = ExFatFs::new(DISK as u32, 0).map_err(fail)?;
    let dirs = unsized_tree(&mut fs, random.below(9)).map_err(fail)?;
    let mut fs = remount(fs).map_err(fail)?;
    fs.lookup("/d0/d0/d0/d0").map_err(fail)?;
    fs.flush_metadata().map_err(fail)?;
    if !MEDIUM.lock().log.is_empty() { return Err(String::from("reading has written")); }
    fs.create_file(fs.root_cluster, "first change").map_err(fail)?;
    for _ in 0..random.below(5) { fs.flush_metadata().map_err(fail)?; }
    crate::fs::blockcache::writeback_flush(DISK);
    let share = random.below(9);
    store(|| random.below(8) < share);
    drop(fs);
    crate::fs::blockcache::invalidate_disk(DISK);
    let mut fs = ExFatFs::new(DISK as u32, 0).map_err(fail)?;
    let mut torn = 0;
    for &dir in &dirs {
        let set = stored(&fs, dir).map_err(fail)?;
        torn += (set[2..4] != ExFatFs::entry_set_checksum(&set, 3).to_le_bytes()) as usize;
        if !fs.read_dir(dir.1).map_err(fail)?.iter().any(|e| e.name == "content") {
            return Err(String::from("content is missing"));
        }
    }
    repair_all(&mut fs, &dirs).map_err(fail)?;
    let fs = remount(fs).map_err(fail)?;
    for (i, &dir) in dirs.iter().enumerate() {
        if !right(&stored(&fs, dir).map_err(fail)?) { return Err(format!("directory {i} was not repaired")); }
    }
    Ok(torn)
}

/// 0: loop, 1: link to a free cluster, 2: free, 3: unknown checksum, 4: no FAT links.
fn damaged(kind: usize) -> Result<bool, FsError> {
    format();
    let mut fs = ExFatFs::new(DISK as u32, 0)?;
    let dirs = unsized_tree(&mut fs, 0)?;
    let (parent, dir, at) = dirs[1];
    match kind {
        0 => fs.write_fat_entry(dir, dir)?,
        1 => fs.write_fat_entry(dir, 400)?,
        2 => { fs.clear_cluster(dir - 2); }
        _ => {
            let mut data = vec![0u8; CLUSTER];
            fs.read_cluster(parent, &mut data)?;
            let set = &mut data[at..at + 96];
            if kind == 3 { set[2] ^= 0x55; } else {
                set[33] |= FLAG_CONTIGUOUS;
                let sum = ExFatFs::entry_set_checksum(set, 3);
                set[2..4].copy_from_slice(&sum.to_le_bytes());
            }
            fs.write_cluster(parent, &data)?;
        }
    }
    fs.metadata_dirty = true;
    let mut fs = remount(fs)?;
    let before = stored(&fs, dirs[1])?;
    repair_all(&mut fs, &dirs)?;
    let fs = remount(fs)?;
    Ok(stored(&fs, dirs[1])? == before && right(&stored(&fs, dirs[0])?) && right(&stored(&fs, dirs[2])?))
}

pub(crate) fn test(ctx: &mut TestContext) {
    super::order::ACROSS_SECTORS.store(true, core::sync::atomic::Ordering::Relaxed);
    crate::drivers::storage::blockdev::mark_removable(DISK);
    crate::drivers::storage::register_device_io(DISK, read, write);
    for clusters in 1..4 {
        ctx.expect_true(matches!(old_directory(clusters), Ok(true)), "a change stores the size");
    }
    ctx.expect_true(matches!(grows_across_clusters(), Ok(true)), "grow with a set across clusters");
    let (mut torn, mut wrong) = (0, 0);
    for seed in 1..=400 {
        match interrupted(seed) {
            Ok(count) => torn += count,
            Err(e) => {
                crate::serial_println!("    directory size, seed {}: {}", seed, e);
                wrong += 1;
                if wrong == 8 { break; }
            }
        }
    }
    crate::serial_println!("    directory size: {} half-stored sets completed", torn);
    ctx.expect_eq(wrong, 0, "an interrupted repair is completed later");
    ctx.expect_true(torn > 0, "the test covers sets across two sectors");
    for kind in 0..5 {
        ctx.expect_true(matches!(damaged(kind), Ok(true)), "a doubtful directory stays as it is");
    }
    crate::drivers::storage::unregister_device_io(DISK);
    *MEDIUM.lock() = Disk { stored: Vec::new(), log: Vec::new(), flushes: 0 };
    super::order::ACROSS_SECTORS.store(false, core::sync::atomic::Ordering::Relaxed);
}
