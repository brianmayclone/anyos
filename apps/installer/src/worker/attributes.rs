//! Metadata on the fresh installation volume. ISO and ESP stat modes are
//! synthetic, so leave the target defaults in place for those sources.
use anyos_std::{error::Error, fs, String};

pub(super) fn directory(path: &str) -> bool {
    let mut st = [0; 7];
    match fs::lstat_result(path, &mut st) {
        Ok(_) => st[0] == 1 && st[2] & 1 == 0,
        Err(Error::NotFound) => fs::mkdir(path) == 0,
        Err(_) => false,
    }
}

pub(super) fn regular_target(path: &str) -> bool {
    let mut st = [0; 7];
    match fs::lstat_result(path, &mut st) {
        Ok(_) => st[0] == 0 && st[2] & 1 == 0,
        Err(Error::NotFound) => true,
        Err(_) => false,
    }
}

pub(super) fn apply(src: &str, dst: &str, mounts: &str) -> Result<(), ()> {
    if !libfiles::volumes::native_copy(mounts, src, dst).ok_or(())? {
        return Ok(());
    }
    let mut st = [0; 7];
    if fs::lstat(src, &mut st) != 0
        || fs::chmod(dst, st[5] as u16) != 0
        || fs::chown(dst, st[3] as u16, st[4] as u16) != 0
    {
        return Err(());
    }
    Ok(())
}

pub(super) fn publish_links(links: &[(String, String)]) -> bool {
    links.is_empty()
        || libfiles::volumes::with_mounts(|mounts| {
            for (src, dst) in links {
                // Reject aliases through a parent created by another install step.
                for (end, _) in dst.match_indices('/').skip(1) {
                    let mut st = [0; 7];
                    if fs::lstat(&dst[..end], &mut st) != 0 || st[0] != 1 || st[2] & 1 != 0 {
                        return None;
                    }
                }
                link(src, dst, mounts).ok()?;
            }
            Some(())
        })
        .is_some()
}

fn link(src: &str, dst: &str, mounts: &str) -> Result<(), ()> {
    let mut buf = [0; fs::PATH_MAX + 1];
    let len = fs::readlink(src, &mut buf) as usize;
    if !(1..=fs::PATH_MAX).contains(&len) {
        return Err(());
    }
    let target = core::str::from_utf8(&buf[..len]).map_err(|_| ())?;
    if fs::symlink(target, dst) != 0 {
        return Err(());
    }
    apply(src, dst, mounts)
}
