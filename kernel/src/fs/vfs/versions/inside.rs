//! Changes inside a file, which keeps its clusters. What it had is copied once
//! while it is open, before the first change.
use super::*;
use core::sync::atomic::AtomicU64;

/// Open files that need no copy: they have one, or were empty when they were
/// opened. Programs often go back in a new file to complete its beginning.
static DONE: [AtomicU64; MAX_OPEN_FILES / 64] = [const { AtomicU64::new(0) }; MAX_OPEN_FILES / 64];

fn bit(slot: FileDescriptor) -> (&'static AtomicU64, u64) {
    (&DONE[slot as usize / 64], 1 << (slot % 64))
}

pub(in crate::fs::vfs) fn opened(slot: FileDescriptor, size: u64) {
    let (word, bit) = bit(slot);
    if size == 0 { word.fetch_or(bit, Ordering::Relaxed) } else { word.fetch_and(!bit, Ordering::Relaxed) };
}

/// Called with the gate of the file, before it is written to. Without a copy
/// the write goes on all the same.
pub(in crate::fs::vfs) fn before_write(slot: FileDescriptor, plan: &DetachedWrite, gate: &extent::FileGate) {
    let (word, bit) = bit(slot);
    if plan.position >= plan.old_size || plan.fs_id != 3 || word.load(Ordering::Relaxed) & bit != 0 {
        return;
    }
    word.fetch_or(bit, Ordering::Relaxed);
    let DetachedWriteBackend::ExFat(driver) = &plan.backend else { return };
    let name = plan.path.rsplit('/').next().unwrap_or("");
    copy(driver, &plan.path, plan.parent_cluster, name, (plan.old_inode, plan.old_size), gate);
}

/// The same before the file is cut. `path` is the one on the volume.
pub(in crate::fs::vfs) fn before_cut(driver: &ExFatFsDriver, path: &str, size: u64, gate: &extent::FileGate) {
    if size == 0 || !driver.lock_inner().keeps_versions() {
        return;
    }
    let Ok((parent, name)) = split_parent_name(path) else { return };
    let found = {
        let fs = driver.lock_inner();
        path::write_parent(&fs, parent, name).and_then(|folder| {
            let folder = crate::fs::exfat::decode_inode(folder.inode).0;
            fs.lookup_in_dir(folder, name).map(|(inode, _, old, ..)| (folder, inode, old))
        })
    };
    if let Ok((folder, inode, old)) = found {
        if size < old {
            copy(driver, path, folder, name, (inode, old), gate);
        }
    }
}

fn copy(driver: &ExFatFsDriver, path: &str, folder: u32, name: &str, (inode, size): (u32, u64), gate: &extent::FileGate) {
    if !driver.lock_inner().keeps_versions() || !wanted(path) {
        return;
    }
    // Others can still write to clusters that they have looked up.
    gate.settle_overwriters();
    let Some(mut job) = driver.lock_inner().begin_copy(folder, name, inode, size) else { return };
    loop {
        let part = driver.lock_inner().copy_part(&mut job);
        match part {
            Ok(false) => {}
            Ok(true) => break,
            Err(_) => return driver.lock_inner().drop_copy(job),
        }
    }
    let _ = driver.lock_inner().finish_copy(job);
}
