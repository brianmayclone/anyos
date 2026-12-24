//! Directories of older images: size 0, and end markers before the last cluster.
use super::links_test::{format, read, store, write, Disk, DISK, MEDIUM};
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

pub(crate) fn test(ctx: &mut TestContext) {
    crate::drivers::storage::blockdev::mark_removable(DISK);
    crate::drivers::storage::register_device_io(DISK, read, write);
    for clusters in 1..4 {
        ctx.expect_true(matches!(old_directory(clusters), Ok(true)), "a change stores the size");
    }
    ctx.expect_true(matches!(grows_across_clusters(), Ok(true)), "grow with a set across clusters");
    crate::drivers::storage::unregister_device_io(DISK);
    *MEDIUM.lock() = Disk { stored: Vec::new(), log: Vec::new(), flushes: 0 };
}
