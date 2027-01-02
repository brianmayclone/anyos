//! A program makes files whose names differ only in letter case. Each keeps
//! its content, also after the folder got another name.
use super::*;
use crate::fs::{permissions::posix::encode, vfs::{self, FsError}};
use crate::kunit::TestContext;
use crate::task::scheduler;
use alloc::{format, string::String, vec::Vec};

const DIR: &str = "/System/var/lxe/rootfs/work/man3";
const MOVED: &str = "/System/var/lxe/rootfs/done";

fn resolved(path: &str) -> Option<String> {
    linux_resolve_translated_path(path, false, true).ok()
}

fn listed(dir: &str) -> Result<Vec<String>, FsError> {
    let marked = case_names::inside("/System/var/lxe/rootfs", dir);
    let mut names: Vec<String> = vfs::read_dir(dir)?.into_iter()
        .map(|e| if marked { String::from(case_names::shown(&e.name)) } else { e.name })
        .filter(|name| !name.starts_with('.') && name.len() < 9).collect();
    names.sort();
    Ok(names)
}

fn run() -> Result<[bool; 10], FsError> {
    let mut dir = String::new();
    for part in DIR.split('/').skip(1) {
        dir = format!("{dir}/{part}");
        vfs::mkdir(&dir)?;
    }
    let small = format!("{DIR}/window.3");
    let large = format!("{DIR}/WINDOW.3");
    vfs::create_symlink(&small, "small")?;
    let folds = matches!(vfs::create_symlink(&large, "large"), Err(FsError::AlreadyExists));
    let same = case_names::own_place(&small).is_none() && !case_names::marked(DIR);
    let free = case_names::own_place(&format!("{DIR}/other")).is_none() && !case_names::marked(DIR);

    let mut shared = true;
    for mode in [0xF19, 0xF91, 0xFFF, encode(0o1755, true), encode(0o775, true)] {
        vfs::set_mode(DIR, mode)?;
        shared &= case_names::own_place(&large).is_none() && !case_names::marked(DIR);
    }

    let tid = scheduler::current_tid();
    vfs::set_mode(DIR, 0xF11)?;
    scheduler::set_thread_identity(tid, 42, 42);
    let rights = case_names::own_place(&large).is_none();
    scheduler::set_thread_identity(tid, 0, 0);
    let rights = rights && !case_names::marked(DIR);

    let own = case_names::own_place(&large).ok_or(FsError::NotFound)?;
    vfs::create_symlink(&own, "large")?;
    linux_resolve_cache_invalidate_path(&own);
    let apart = own != large && resolved(&large).as_deref() == Some(own.as_str())
        && resolved(&small).as_deref() == Some(small.as_str())
        && case_names::own_place(&large).is_none() && case_names::own_place(&own).is_none();
    let names = listed(DIR)? == ["WINDOW.3", "window.3"];

    // What programs do with a folder keeps the mark.
    vfs::set_mode(DIR, encode(0o755, true))?;
    for i in 0..300 {
        vfs::create_symlink(&format!("{DIR}/a-name-long-enough-to-grow-the-folder-{i}"), "x")?;
    }
    vfs::rename(DIR, MOVED)?;
    linux_resolve_cache_invalidate_path(DIR);
    linux_resolve_cache_invalidate_path(MOVED);
    let target = |name: &str| resolved(&format!("{MOVED}/{name}")).and_then(|path| vfs::readlink(&path).ok());
    let moved = target("WINDOW.3").as_deref() == Some("large") && target("window.3").as_deref() == Some("small")
        && listed(MOVED)? == ["WINDOW.3", "window.3"];

    // dpkg unpacks both beside their names, then the second one moves.
    let new = format!("{MOVED}/Pair.new.~80~");
    vfs::create_symlink(&format!("{MOVED}/pair"), "first")?;
    let place = case_names::own_place_after(&new, &format!("{MOVED}/Pair"));
    let unpacked = place.as_deref() == Some(format!("{MOVED}/Pair.~8~").as_str())
        && case_names::own_place_after(&format!("{MOVED}/tmp"), &format!("{MOVED}/Pair")).is_none();
    let windows = vfs::stat(MOVED)?.dos_attrs & crate::fs::exfat::DOS_MASK == 0;
    Ok([folds, same, free, shared, rights, apart, names, moved, unpacked, windows])
}

pub(crate) fn test(ctx: &mut TestContext) {
    let result = vfs::extent_test::on_test_root(run);
    scheduler::set_thread_identity(scheduler::current_tid(), 0, 0);
    let names = [
        "the volume folds case",
        "a name that exists gets no second file",
        "a free name needs no place of its own",
        "nobody gets one in a folder that others may write to",
        "only who may create names in the folder",
        "each name leads to its own file",
        "both names are listed as they were given",
        "both are there after the folder grew and got another name",
        "a file with its own place keeps one under the next name",
        "other programs see no attribute",
    ];
    match result {
        Some(Ok(checks)) => for (ok, name) in checks.into_iter().zip(names) { ctx.expect_true(ok, name); },
        Some(Err(e)) => {
            crate::serial_println!("    {e:?}");
            ctx.expect_true(false, "files for the test");
        }
        None => ctx.expect_true(false, "volume for the test"),
    }
}
