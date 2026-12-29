//! Path handling and symlink resolution helpers for the VFS.

use super::{FsError, FsType, MountPoint, ResolvedEntry};
use crate::fs::exfat::ExFatFs;
use crate::fs::file::FileType;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// Maximum depth for symlink resolution (prevents infinite loops).
pub const MAX_SYMLINK_DEPTH: u32 = 20;

/// Split a path into (parent_dir, filename).
/// "/System/hello.txt" -> ("/System", "hello.txt")
/// "/hello.txt" -> ("/", "hello.txt")
pub fn split_parent_name(path: &str) -> Result<(&str, &str), FsError> {
    let path = path.trim_end_matches('/');
    if path.is_empty() || path == "/" {
        return Err(FsError::InvalidPath);
    }
    match path.rfind('/') {
        Some(0) => Ok(("/", &path[1..])),
        Some(pos) => Ok((&path[..pos], &path[pos + 1..])),
        None => Err(FsError::InvalidPath),
    }
}

/// Check if a path targets the /dev filesystem.
pub fn is_dev_path(path: &str) -> bool {
    path == "/dev" || path.starts_with("/dev/")
}

/// Extract the device name from a /dev path (strips "/dev/" prefix).
pub fn dev_name(path: &str) -> &str {
    if path.len() > 5 {
        &path[5..]
    } else {
        ""
    }
}

/// Finde den Sub-Mount-Point, dessen Pfad ein Präfix von `path` ist (longest match).
///
/// Unterstützt beliebige Mount-Pfade außer `/` (Root-Dispatch läuft separat)
/// und `/dev` (DevFs wird über `is_dev_path` abgehandelt). Damit können sowohl
/// klassische `/mnt/*`-Mounts als auch System-Mounts wie `/System` auf einem
/// eigenen FS-Treiber liegen.
///
/// Returns `(mount_path, relative_path, fs_type)` bei Match, sonst `None`.
pub fn find_submount<'a>(
    path: &'a str,
    mount_points: &[MountPoint],
) -> Option<(&'a str, &'a str, FsType)> {
    submount(path, mount_points, |_| true)
}

/// The same for somebody who names a file: a volume behind a closed folder is
/// not found. The walk on the volume before it then fails at that folder.
pub fn enter_submount<'a>(
    path: &'a str,
    mount_points: &[MountPoint],
) -> Option<(&'a str, &'a str, FsType)> {
    submount(path, mount_points, |mount| mount.reachable(path))
}

fn submount<'a>(
    path: &'a str,
    mount_points: &[MountPoint],
    reachable: impl Fn(&MountPoint) -> bool,
) -> Option<(&'a str, &'a str, FsType)> {
    let mut best_len = 0usize;
    let mut best_type = FsType::Fat;
    let mut found = false;
    for mount_point in mount_points {
        // Root und /dev werden über eigene Dispatch-Pfade behandelt — hier nur
        // echte Sub-Mounts betrachten, egal ob /mnt/*, /System, /Applications usw.
        if mount_point.path == "/" || mount_point.path == "/dev" {
            continue;
        }
        let mount_path = mount_point.path.as_str();
        if path == mount_path {
            if mount_path.len() > best_len && reachable(mount_point) {
                best_len = mount_path.len();
                best_type = mount_point.fs_type;
                found = true;
            }
        } else if path.len() > mount_path.len()
            && path.as_bytes()[mount_path.len()] == b'/'
            && path.starts_with(mount_path)
            && mount_path.len() > best_len
            && reachable(mount_point)
        {
            best_len = mount_path.len();
            best_type = mount_point.fs_type;
            found = true;
        }
    }

    if found {
        let relative = if path.len() > best_len {
            &path[best_len..]
        } else {
            "/"
        };
        Some((&path[..best_len], relative, best_type))
    } else {
        None
    }
}

/// Normalize a path by resolving `.` and `..` components.
pub fn normalize_path(path: &str) -> String {
    let mut parts = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if !parts.is_empty() {
                    parts.pop();
                }
            }
            _ => parts.push(part),
        }
    }

    if parts.is_empty() {
        String::from("/")
    } else {
        let mut result = String::new();
        for part in &parts {
            result.push('/');
            result.push_str(part);
        }
        result
    }
}

/// Resolve a path on exFAT, following symlinks at intermediate components.
/// If `follow_last` is true, also follow a symlink at the final component.
pub fn resolve_exfat_path(
    exfat: &ExFatFs,
    path: &str,
    follow_last: bool,
) -> Result<ResolvedEntry, FsError> {
    resolve_exfat_inner(exfat, path, follow_last, 0, None)
}

pub(super) fn write_parent(exfat: &ExFatFs, path: &str, leaf: &str) -> Result<ResolvedEntry, FsError> {
    let found = resolve_exfat_inner(exfat, path, true, 0, Some(leaf))?;
    // Without a leaf the path names the file itself.
    if leaf.is_empty() { Ok(found) } else { found.entered(path) }
}

fn resolve_exfat_inner(
    exfat: &ExFatFs,
    path: &str,
    follow_last: bool,
    depth: u32,
    write_leaf: Option<&str>,
) -> Result<ResolvedEntry, FsError> {
    if depth > MAX_SYMLINK_DEPTH {
        return Err(FsError::IoError);
    }

    // Also by a link or a mount of a Linux program, which `route` cannot know.
    #[cfg(target_arch = "x86_64")]
    if crate::syscall::windows::hives::hidden_on(exfat, path) {
        return Err(FsError::NotFound);
    }
    let path = path.trim_start_matches('/');
    if path.is_empty() {
        return Ok(ResolvedEntry {
            dos_attrs: 0,
            inode: exfat.root_cluster(),
            file_type: FileType::Directory,
            size: 0,
            is_symlink: false,
            uid: 0,
            gid: 0,
            mode: 0xFFF,
            maintained: false,
            times: Default::default(),
        });
    }

    // Allocate a component list only if symlink expansion needs it.
    let mut components = path.split('/').filter(|part| !part.is_empty()).enumerate().peekable();
    let mut current_cluster = exfat.root_cluster();

    while let Some((idx, component)) = components.next() {
        let is_last = components.peek().is_none();
        let (inode, file_type, size, is_symlink, uid, gid, mode, times, dos_attrs) =
            exfat.lookup_component(current_cluster, component, is_last).map_err(|e| {
                // Only a final component can be a file.
                if is_last && write_leaf.is_none_or(str::is_empty) { e } else { e.as_parent() }
            })?;

        if is_symlink && (!is_last || follow_last) {
            let target = exfat.readlink(inode, size)?;
            let components: Vec<_> = path.split('/').filter(|part| !part.is_empty()).collect();
            let next_path = resolve_symlink_target_path(&components, idx, &target);
            if crate::fs::exfat::links::hidden(&next_path)
                || crate::syscall::linux::link_leads_out(path, &next_path)
            {
                return Err(FsError::NotFound);
            }
            if let Some(leaf) = write_leaf {
                if !leaf.is_empty() {
                    super::follow::not_a_link(true)?;
                }
                if super::follow::leaves_home(path_to(path, idx), uid, &next_path) {
                    return Err(FsError::PermissionDenied);
                }
                super::protected::alias(path, &next_path, leaf)?;
            }
            return resolve_exfat_inner(exfat, &next_path, follow_last, depth + 1, write_leaf);
        }

        if !is_last && file_type != FileType::Directory {
            return Err(FsError::NotADirectory);
        }

        if is_last {
            return Ok(ResolvedEntry {
                dos_attrs,
                inode,
                file_type,
                size,
                is_symlink,
                uid,
                gid,
                mode,
                maintained: write_leaf.is_some() && super::protected::maintains(path),
                times,
            });
        }

        super::enter::enter(uid, gid, mode, path)?;
        let (cluster, _) = crate::fs::exfat::decode_inode(inode);
        current_cluster = cluster;
    }

    Err(FsError::NotFound)
}

/// `path` up to its part number `idx`
fn path_to(path: &str, idx: usize) -> &str {
    let end = path.split('/').filter(|part| !part.is_empty()).nth(idx)
        .map_or(path.len(), |part| part.as_ptr() as usize - path.as_ptr() as usize + part.len());
    &path[..end]
}

fn resolve_symlink_target_path(components: &[&str], idx: usize, target: &str) -> String {
    let mut next_path = String::new();
    if target.starts_with('/') {
        next_path.push_str(target);
    } else {
        next_path.push('/');
        for component in &components[..idx] {
            next_path.push_str(component);
            next_path.push('/');
        }
        next_path.push_str(target);
    }

    for component in &components[idx + 1..] {
        if !next_path.ends_with('/') {
            next_path.push('/');
        }
        next_path.push_str(component);
    }

    normalize_path(&next_path)
}
