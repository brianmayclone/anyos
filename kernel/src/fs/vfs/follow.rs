//! Links on the way to something that a native program changes.
//!
//! Reading follows links in the walk itself. For a change the path is resolved
//! first, so that every check afterwards sees the place that really changes.
//! The change itself follows no link any more (`path::write_parent`,
//! `not_a_link`): one that was put there in between is an error.
//!
//! The Linux layer has rules of its own and resolves links before the VFS gets
//! a name. Windows programs get no access through links at all.
use super::*;
use crate::fs::exfat::{decode_inode, links as store};
use crate::task::{abi::AbiPersonality, scheduler};

const MAX_LINKS: usize = 16;
const LINUX: &str = "/System/var/lxe/rootfs";
/// A link in one of these has a meaning for the programs there only. An
/// absolute one starts at their own root.
const AREAS: [&str; 5] = [LINUX, "/System/var/lxe", "/System/var/wxe", "/System/var/axe", "/System/mxe"];
/// Not files of this volume, whatever lies below the names.
const ELSEWHERE: [&str; 4] = ["/dev", "/proc", "/mnt", "/Volumes"];

/// Where a change of the content of `path` goes. Links in it are followed, also
/// one at the end. The file behind it does not have to exist.
pub(crate) fn target(path: &str) -> Result<String, FsError> {
    resolve(path, true)
}

/// Where the name `path` is, to create, remove or rename it. A link at the end
/// is such a name itself.
pub(crate) fn name(path: &str) -> Result<String, FsError> {
    resolve(path, false)
}

/// How much of `path` names the root that absolute links there start at: that
/// of the Linux programs, or of the volume. No link leads above it.
pub(crate) fn link_root(path: &str) -> usize {
    if below(path, LINUX) {
        return LINUX.len();
    }
    if !matches!(tmpfs::route(path), tmpfs::Route::Native) {
        return 0;
    }
    vfs_lock().as_ref().and_then(|vfs| links::volume(vfs, path)).map_or(0, |(mount, _)| mount.len())
}

fn resolve(path: &str, last: bool) -> Result<String, FsError> {
    let unchanged = || Ok(String::from(path));
    if scheduler::current_thread_abi() != AbiPersonality::AnyOs || !matches!(tmpfs::route(path), tmpfs::Route::Native) {
        return unchanged();
    }
    let volume = links::volume(vfs_lock().as_ref().ok_or(FsError::IoError)?, path);
    let Some((mount, driver)) = volume else { return unchanged() };
    let Some(place) = walk(&driver.lock_inner(), &path[mount.len()..], &mount, last)? else { return unchanged() };
    let place = mount + &place;
    // A volume can lie below the folder that a link leads to.
    let vfs = vfs_lock();
    let state = vfs.as_ref().ok_or(FsError::IoError)?;
    let here = links::volume(state, &place).is_some_and(|(_, found)| Arc::ptr_eq(&found, &driver));
    if here && matches!(tmpfs::route(&place), tmpfs::Route::Native) { Ok(place) } else { Err(FsError::PermissionDenied) }
}

/// The path on the volume without links, or None if there was none.
fn walk(fs: &ExFatFs, path: &str, mount: &str, last: bool) -> Result<Option<String>, FsError> {
    let caller = scheduler::current_thread_uid();
    let root = decode_inode(fs.root_cluster()).0;
    // What is left, the next part at the end, and the folders passed so far.
    let mut left: Vec<String> = parts(path).rev().map(String::from).collect();
    let mut passed: Vec<(String, u32)> = Vec::new();
    let mut links = 0;
    let mut within: Vec<&str> = Vec::new();
    while let Some(part) = left.pop() {
        // Only from links. The step goes back from where they led.
        if part == ".." {
            passed.pop();
            continue;
        }
        let folder = passed.last().map_or(root, |(_, cluster)| *cluster);
        let (inode, kind, size, is_link, uid, gid, mode, ..) = match fs.lookup_in_dir(folder, &part) {
            Ok(found) => found,
            // The change itself says what is wrong, or creates it.
            Err(FsError::NotFound | FsError::HardLink(_)) => {
                if links != 0 && left.iter().any(|part| part == "..") {
                    return Err(FsError::NotFound);
                }
                passed.push((part, 0));
                passed.extend(left.drain(..).rev().map(|part| (part, 0)));
                break;
            }
            Err(e) => return Err(e),
        };
        let at = joined(&passed) + "/" + &part;
        if !is_link {
            if kind == FileType::Directory {
                if !left.is_empty() {
                    enter::enter(uid, gid, mode, &at)?;
                }
            } else if !left.is_empty() {
                return Err(FsError::NotADirectory);
            }
            passed.push((part, decode_inode(inode).0));
            continue;
        }
        if left.is_empty() && !last {
            passed.push((part, 0));
            break;
        }
        links += 1;
        if links > MAX_LINKS {
            return Err(FsError::IoError);
        }
        // Otherwise somebody could lead a program of another account, or the
        // system, to a file that only this one may change.
        if uid != 0 && uid != caller {
            return Err(FsError::PermissionDenied);
        }
        if mount.is_empty() && left.is_empty() && below(&at, LINUX) {
            return Err(FsError::PermissionDenied);
        }
        if mount.is_empty() {
            within.extend(area(&at));
        }
        let to = fs.readlink(inode, size)?;
        if to.starts_with('/') {
            passed.clear();
        }
        left.extend(parts(&to).rev().map(String::from));
    }
    if links == 0 {
        return Ok(None);
    }
    let place = if passed.is_empty() { String::from("/") } else { joined(&passed) };
    if store::hidden(&place) {
        return Err(FsError::NotFound);
    }
    // Not at each link: a later one can change what `..` means.
    // One link can lead to the next one in a smaller area, so all of them count.
    if within.iter().any(|area| !below(&place, area)) || (mount.is_empty() && elsewhere(&place)) {
        return Err(FsError::PermissionDenied);
    }
    Ok(Some(place))
}

fn parts(path: &str) -> impl DoubleEndedIterator<Item = &str> {
    path.split('/').filter(|part| !matches!(*part, "" | "."))
}

fn joined(parts: &[(String, u32)]) -> String {
    parts.iter().fold(String::new(), |path, (part, _)| path + "/" + part)
}

fn below(path: &str, folder: &str) -> bool {
    let mut parts = parts(path);
    self::parts(folder).all(|wanted| parts.next().is_some_and(|part| part.eq_ignore_ascii_case(wanted)))
}

/// The area that a link at this place must not lead out of
fn area(at: &str) -> Option<&'static str> {
    AREAS.into_iter().find(|area| below(at, area))
}

/// Whether a link leads out of a folder in `/Users/NAME` where somebody else than
/// the system or the caller has put it. Otherwise it could take a program of an
/// administrator or of another account to a file of that one. Native changes
/// refuse all links of others. Programs of Linux and macOS may use those within
/// the folder. Both paths are normalized ones on the volume.
pub(super) fn leaves_home(link: &str, owner: u16, target: &str) -> bool {
    if owner == 0 || owner == scheduler::current_thread_uid() {
        return false;
    }
    let mut way = parts(link);
    if !way.next().is_some_and(|part| part.eq_ignore_ascii_case("Users")) {
        return false;
    }
    let (Some(name), Some(folder)) = (way.next(), way.next()) else { return false };
    // Without another part the link is in `/Users/NAME` itself.
    way.next().is_none() || !below(target, &alloc::format!("/Users/{name}/{folder}"))
}

/// The same for the names that programs use, on any volume
pub(crate) fn leads_home_out(link: &str, owner: u16, target: &str) -> bool {
    if owner == 0 || owner == scheduler::current_thread_uid() {
        return false;
    }
    let Some((mount, _)) = vfs_lock().as_ref().and_then(|vfs| links::volume(vfs, link)) else { return false };
    let target = if below(target, &mount) { &target[mount.len()..] } else { "/" };
    leaves_home(&link[mount.len()..], owner, target)
}

fn elsewhere(place: &str) -> bool {
    ELSEWHERE.iter().any(|folder| below(place, folder))
}

/// For the entry that a change has reached.
pub(super) fn not_a_link(is_link: bool) -> Result<(), FsError> {
    if is_link && !scheduler::current_thread_abi().is_linux() { Err(FsError::PermissionDenied) } else { Ok(()) }
}

/// Like `target`, as if the volume mounted at `mount` was the system disk.
#[cfg(feature = "kunit")]
pub(super) fn target_on_system(mount: &str, path: &str) -> Result<Option<String>, FsError> {
    let (_, driver) = links::volume(vfs_lock().as_ref().ok_or(FsError::IoError)?, mount).ok_or(FsError::IoError)?;
    let place = walk(&driver.lock_inner(), path, "", true);
    place
}

#[cfg(feature = "kunit")]
pub(super) fn areas() -> bool {
    area("/System/var/lxe/rootfs/usr/bin/x") == Some(LINUX)
        && area("/system/VAR/lxe/db") == Some("/System/var/lxe")
        && area("/System/var/wxe/drive_c/a").is_some()
        && area("/System/mxe/root/a").is_some()
        && area("/System/var/lxe-old/a").is_none()
        && area("/Users/a").is_none()
        && ["/dev/null", "/Volumes/a", "/proc", "/MNT/a"].iter().all(|place| elsewhere(place))
        && !elsewhere("/device/a")
        && link_root("/System/var/lxe/rootfs/usr/bin/x") == LINUX.len()
        && link_root("/System/var/lxe/rootfs2/x") == 0
}
