//! Per-user F-Droid APK cache. Only the authenticated, unexpired index can
//! select an object. A filename or a previous verification never authorizes it.
use super::{directory, info, publish, read, repo, Package, TWO_FAS};
use anyos_std::{format, fs, println, String, Vec};

const MAX_BYTES: usize = 128 << 20;
const MAX_FILES: usize = 24;

fn folder(dir: &str) -> String {
    format!("{dir}/fdroid-cache")
}

fn safe(dir: &str) -> bool {
    info(dir).is_some_and(|s| s[0] == 1 && s[2] & 1 == 0)
}

// Evict superseded packages on refresh. Without `packages` nobody has read the
// catalog, and only the limits count. Under pressure keep the newest
// downloads first. Leave foreign files, links and directories untouched.
pub(super) fn prune(dir: &str, packages: Option<&[Package]>, reserve: Option<&Package>) -> bool {
    let root = folder(dir);
    if !safe(&root) {
        return false;
    }
    let Ok(items) = fs::read_dir(&root) else {
        return false;
    };
    let mut objects = Vec::new();
    let mut removed = 0;
    for item in items {
        if item.is_dir() || item.is_symlink {
            continue;
        }
        let Some(hash) = item.name.strip_suffix(".apk") else {
            continue;
        };
        if hash.len() != 64 || !hash.bytes().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        let file = format!("{root}/{}", item.name);
        let Some(s) = info(&file) else { continue };
        if s[0] != 0 || s[2] & 1 != 0 {
            continue;
        }
        let current = packages.is_none_or(|packages| {
            packages.iter().any(|p| p.id != TWO_FAS && p.digest == hash && p.size == s[1] as usize)
        });
        if !current || reserve.is_some_and(|p| p.digest == hash) {
            if fs::unlink(&file) != 0 {
                return false;
            }
            removed += 1;
        } else {
            objects.push((s[6], s[1] as usize, file));
        }
    }
    objects.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    let mut count = usize::from(reserve.is_some());
    let mut bytes = reserve.map_or(0, |p| p.size);
    for (_, size, path) in objects {
        if count < MAX_FILES && bytes + size <= MAX_BYTES {
            count += 1;
            bytes += size;
        } else if fs::unlink(&path) != 0 {
            return false;
        } else {
            removed += 1;
        }
    }
    if removed != 0 {
        println!("AXE_CACHE_PRUNED {}", removed);
    }
    true
}

pub(super) fn lookup(dir: &str, p: &Package) -> Option<Vec<u8>> {
    let root = folder(dir);
    if p.id == TWO_FAS || !safe(&root) {
        return None;
    }
    let file = format!("{root}/{}.apk", p.digest);
    let s = info(&file)?;
    if s[0] != 0 || s[2] & 1 != 0 {
        return None;
    }
    let valid = read(&file, p.size).and_then(|bytes| repo::verify_apk(bytes, p));
    match valid {
        Ok(bytes) => {
            println!("AXE_CACHE_HIT {}", p.id);
            Some(bytes)
        }
        Err(_) => {
            println!("AXE_CACHE_REJECTED {}", p.id);
            let _ = fs::unlink(&file);
            None
        }
    }
}

// The installed file has already been published. Cache write errors must
// never change installation success or cause removal of the working copy.
pub(super) fn remember(dir: &str, packages: Option<&[Package]>, p: &Package, verified: &[u8]) {
    // A very large package would push all others out.
    if p.id == TWO_FAS || p.size > MAX_BYTES / 2 {
        return;
    }
    let root = folder(dir);
    if directory(&root).is_err() || !prune(dir, packages, Some(p)) {
        return;
    }
    let file = format!("{root}/{}.apk", p.digest);
    if info(&file).is_none() && publish(&file, verified).is_ok() {
        println!("AXE_CACHE_STORED {}", p.id);
    }
}
