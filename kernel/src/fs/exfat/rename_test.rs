//! Renaming with a disk that fails at any access, with an interruption at any
//! point, and with a full volume.
use super::links_test::{content, format, inode_of, read, store, write, Disk, Random, DISK, MEDIUM};
use super::*;
use crate::kunit::TestContext;
use alloc::format;
use core::sync::atomic::AtomicUsize;

/// Accesses until the disk fails, and how many of them fail then.
static UNTIL: AtomicUsize = AtomicUsize::new(usize::MAX);
static FAILS: AtomicUsize = AtomicUsize::new(0);

fn works() -> bool {
    let left = UNTIL.load(AtomicOrdering::Relaxed);
    if left == usize::MAX { return true; }
    if left > 0 {
        UNTIL.store(left - 1, AtomicOrdering::Relaxed);
        return true;
    }
    let fails = FAILS.load(AtomicOrdering::Relaxed);
    if fails > 0 { FAILS.store(fails - 1, AtomicOrdering::Relaxed); }
    fails == 0
}

fn failing_read(disk: u8, lba: u32, count: u32, out: &mut [u8]) -> bool {
    works() && read(disk, lba, count, out)
}

fn failing_write(disk: u8, lba: u32, count: u32, data: &[u8]) -> bool {
    works() && write(disk, lba, count, data)
}

/// Which of the two files a name has.
fn file_at(fs: &ExFatFs, dir: u32, name: &str) -> Result<Option<usize>, String> {
    let (inode, size) = match inode_of(fs, dir, name) {
        Ok((inode, size, _)) => (inode, size),
        Err(FsError::NotFound) => return Ok(None),
        Err(e) => return Err(format!("{name}: {e:?}")),
    };
    let mut data = vec![0; size as usize];
    let n = fs.read_file(inode, 0, &mut data).map_err(|e| format!("{name}: {e:?}"))?;
    data.truncate(n);
    (1..3).find(|&file| content(file) == data).map(Some).ok_or(format!("{name}: foreign content"))
}

fn forget_caches(fs: &ExFatFs, dirs: [u32; 2]) {
    dirs.iter().for_each(|&dir| fs.dir_cache_clear_dir(dir));
}

/// Try again after an interruption, without replacing anything. Returns whether
/// both names were there.
fn again(fs: &mut ExFatFs, from: u32, old: &str, to: u32, new: &str) -> Result<bool, String> {
    let both = file_at(fs, from, old)? == Some(1) && file_at(fs, to, new)? == Some(1);
    // Names of a shared file are counted, so one more of them harms nothing.
    if !both || fs.place(from, old).is_ok_and(|place| place.found.link().is_some()) { return Ok(false); }
    fs.rename_to_free(from, old, to, new).map_err(|e| format!("again {e:?}"))?;
    // Its clusters must not be free now.
    fs.create_file(to, "later").and_then(|_| fs.write_file(0, 0, &content(2), 0)).ok();
    forget_caches(fs, [from, to]);
    if file_at(fs, from, old)?.is_some() || file_at(fs, to, new)? != Some(1) || !fs.index_agrees(from) {
        return Err(String::from("the second attempt lost something"));
    }
    Ok(true)
}

/// The same with a folder that has both names
fn folder_twice() -> Result<bool, FsError> {
    format();
    let mut fs = ExFatFs::new(DISK as u32, 0)?;
    let root = fs.root_cluster;
    let (from, to) = (fs.create_dir(root, "from")?, fs.create_dir(root, "to")?);
    let moved = fs.create_dir(from, "folder")?;
    fs.create_file(moved, "inside")?;
    fs.create_dir(to, "other")?;
    let source = fs.place(from, "folder")?;
    let (set, entry) = fs.renamed_set(&source, &ExFatFs::encode_name_utf16("folder"))?;
    fs.insert_entry_set(to, "folder", &set, entry)?;
    let other = matches!(fs.rename_to_free(from, "folder", to, "other"), Err(FsError::AlreadyExists));
    fs.rename_to_free(from, "folder", to, "folder")?;
    forget_caches(&fs, [from, to]);
    let gone = matches!(fs.lookup_in_dir(from, "folder"), Err(FsError::NotFound));
    let there = matches!(fs.lookup_in_dir(to, "folder"), Ok((inode, FileType::Directory, ..)) if decode_inode(inode).0 == moved);
    // A cluster that was given back would be the next one here.
    let fresh = (0..8).all(|i| fs.create_dir(root, &format!("n{i}")).is_ok_and(|cluster| cluster != moved));
    Ok(other && gone && there && fresh && fs.lookup_in_dir(moved, "inside").is_ok())
}

fn round(seed: u64, failed: &mut u32, twice: &mut u32) -> Result<(), String> {
    let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let fail = |e: FsError| format!("setup {e:?}");
    format();
    // Exercise retry on images written by older kernels without notes.
    let protected = seed % 2 == 0;

    super::rename_note_test::WITHOUT.store(!protected, AtomicOrdering::Relaxed);
    let fs = ExFatFs::new(DISK as u32, 0);
    super::rename_note_test::WITHOUT.store(false, AtomicOrdering::Relaxed);
    let mut fs = fs.map_err(fail)?;
    let dirs = [fs.root_cluster, fs.create_dir(fs.root_cluster, "d").map_err(fail)?];
    let from = dirs[random.below(2)];
    let to = dirs[random.below(2)];
    let old = format!("Old{}", "a".repeat(random.below(40)));
    let case_only = from == to && random.below(5) == 0;
    let new = if case_only { old.to_uppercase() } else { format!("new{}", "b".repeat(random.below(40))) };
    let exists = !case_only && random.below(2) == 0;
    let mut files = vec![(from, old.clone(), 1)];
    if exists { files.push((to, new.clone(), 2)); }
    if random.below(2) == 0 { files.reverse(); }
    for (index, (dir, name, file)) in files.into_iter().enumerate() {
        for i in 0..random.below(30) {
            let filler = format!("x{index}{i}{}", "y".repeat(random.below(20)));
            fs.create_file(dir, &filler).map_err(fail)?;
        }
        fs.create_file(dir, &name).map_err(fail)?;
        let (inode, size) = fs.write_file(0, 0, &content(file), 0).map_err(fail)?;
        fs.update_entry(dir, &name, size, inode).map_err(fail)?;
        if random.below(4) == 0 {
            fs.move_to_store(dir, &name).map_err(fail)?;
        }
    }
    let full = random.below(4) == 0;
    if full { while fs.alloc_cluster().is_ok() {} }
    fs.link_barrier().map_err(fail)?;

    // 0: no failure, 1: an access fails, 2: the disk is gone for a while.
    let kind = random.below(3);
    if kind > 0 {
        FAILS.store(if kind == 1 { 1 } else { 1000 }, AtomicOrdering::Relaxed);
        UNTIL.store(random.below(12), AtomicOrdering::Relaxed);
    }
    let result = fs.rename_entry(from, &old, to, &new);
    UNTIL.store(usize::MAX, AtomicOrdering::Relaxed);
    if result.is_err() { *failed += 1; }
    if dirs.iter().any(|&dir| !fs.index_agrees(dir)) {
        return Err(format!("the index differs from the directory (kind {kind}, full {full}, {result:?})"));
    }
    if kind == 0 && !full {
        if let Err(e) = &result { return Err(format!("rename {e:?}")); }
    }

    let check = |fs: &ExFatFs, crashed: bool, remounted: bool| -> Result<(), String> {
        forget_caches(fs, dirs);
        let (at_old, at_new) = (file_at(fs, from, &old)?, file_at(fs, to, &new)?);
        let target = exists.then_some(2);
        let before = at_old == Some(1) && (case_only || at_new == target);
        let after = at_new == Some(1) && (case_only || at_old.is_none());
        let ok = match (crashed, &result) {
            (false, Ok(())) => after,
            // Without a disk nothing can be undone. The file has both names,
            // and the next mount completes the rename.
            (false, Err(_)) => before || (kind == 2 && at_new == Some(1)
                && (at_old == Some(1) || remounted && at_old.is_none())),
            // Both names of the renamed file can be stored.
            (true, _) => (at_old == Some(1) || at_new == Some(1))
                && (at_new == Some(1) || at_new == target),
        };
        // Not both, unless the file has several names anyway.
        let single = !remounted || case_only || !matches!((at_old, at_new), (Some(1), Some(1)))
            || matches!(inode_of(fs, from, &old), Ok((_, _, Some(_))));
        let names = [from, to].map(|dir| fs.read_dir(dir).unwrap_or_default());
        let exact = !case_only || crashed || result.is_err() || names[0].iter().any(|e| e.name == new);
        if ok && exact && single { Ok(()) } else {
            Err(format!("crash {crashed}: {result:?}, old name {at_old:?}, new name {at_new:?}"))
        }
    };
    let context = |e: String| format!(
        "{e} (kind {kind}, full {full}, exists {exists}, case {case_only}, same directory {}, {} to {})",
        from == to, old.len(), new.len(),
    );
    check(&fs, false, false).map_err(context)?;
    let crash = random.below(2) == 0;
    if crash {
        crate::fs::blockcache::writeback_flush(DISK);
        let share = random.below(9);
        store(|| random.below(8) < share);
    } else {
        fs.link_barrier().map_err(fail)?;
    }
    drop(fs);
    crate::fs::blockcache::invalidate_disk(DISK);
    super::rename_note_test::WITHOUT.store(!protected, AtomicOrdering::Relaxed);
    let fs = ExFatFs::new(DISK as u32, 0);
    super::rename_note_test::WITHOUT.store(false, AtomicOrdering::Relaxed);
    let mut fs = fs.map_err(fail)?;
    check(&fs, crash, protected).map_err(context)?;
    if !case_only && again(&mut fs, from, &old, to, &new).map_err(context)? { *twice += 1; }
    Ok(())
}

pub(crate) fn test(ctx: &mut TestContext) {
    crate::drivers::storage::blockdev::mark_removable(DISK);
    crate::drivers::storage::register_device_io(DISK, failing_read, failing_write);
    let first = option_env!("ANYOS_KUNIT_SEED").and_then(|s| s.parse().ok()).unwrap_or(1u64);
    let (mut wrong, mut failed, mut twice) = (0, 0, 0);
    for seed in first..first + 1500 {
        if let Err(e) = round(seed, &mut failed, &mut twice) {
            crate::serial_println!("    rename, seed {}: {}", seed, e);
            wrong += 1;
            if wrong == 12 { break; }
        }
    }
    crate::serial_println!("    rename: {} calls reported an error, {} left both names", failed, twice);
    let folder = folder_twice();
    crate::drivers::storage::unregister_device_io(DISK);
    *MEDIUM.lock() = Disk { stored: Vec::new(), log: Vec::new(), flushes: 0 };
    ctx.expect_eq(wrong, 0, "a failed or interrupted rename loses nothing");
    ctx.expect_true(failed > 100, "the test covers failures");
    ctx.expect_true(twice > 10, "and files with both names, which a second attempt finishes");
    ctx.expect_true(folder.unwrap_or(false), "a folder with both names keeps its files");
}
