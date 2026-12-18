//! Propagation for pinned directory mounts and their tmpfs children.
//! All members of a family originate from a single LXE launch. A shared
//! subtree retains the same canonical path across unshare(CLONE_NEWNS).
use super::*;

pub(super) fn change(ns: &Arc<MountNamespace>, target: u64, flags: u64) -> Result<(), i32> {
    let mode = flags & PROPAGATION;
    if mode.count_ones() != 1 || flags & !(PROPAGATION | MS_REC | MS_SILENT) != 0 {
        return Err(EINVAL);
    }
    if mode == MS_UNBINDABLE {
        return Err(EOPNOTSUPP);
    }
    let raw = handlers::helpers::read_user_str_safe(target).ok_or(EFAULT)?;
    if raw.is_empty() {
        return Err(ENOENT);
    }
    let path = linux_absolute_path(raw);
    let implicit = path == "/" || path == "/proc";
    if !implicit && !ns.bindings.lock().iter().any(|b| *b.target == path) {
        require_directory(&path)?;
        return Err(EINVAL);
    }
    let mut members = ns.family.lock();
    let mut table = ns.bindings.lock();
    let root = table.iter().rfind(|b| *b.target == path);
    if !implicit && root.is_none() {
        return Err(EINVAL);
    }
    let selected = |b: &DirectoryBind| {
        *b.target == path
            || (flags & MS_REC != 0 && (path == "/" || linux_path_under_rootfs(&path, &b.target)))
    };
    if mode == MS_SHARED {
        // Only pinned self-binds can establish new peer groups. Other
        // trees require alias rebasing or synthetic filesystem support.
        if pivoted(&table) || !root.is_some_and(pinned_directory) {
            return Err(EOPNOTSUPP);
        }
        let mut changes = Vec::new();
        for (i, b) in table.iter().enumerate().filter(|(_, b)| selected(b)) {
            if b.shared == 0 {
                changes.push((i, next_mount_id()?));
            }
        }
        members.retain(|p| p.strong_count() != 0);
        let me = Arc::downgrade(ns);
        if !members.iter().any(|p| p.ptr_eq(&me)) {
            members.push(me);
        }
        for (i, id) in changes {
            table[i].shared = id;
        }
    } else {
        // A shared mount with surviving peers needs a one-way master
        // for MS_SLAVE. Do not silently detach it as MS_PRIVATE.
        if mode == MS_SLAVE && table.iter().any(|b| selected(b) && b.shared != 0) {
            for peer in members.iter().filter_map(|p| p.upgrade()) {
                if peer.id != ns.id
                    && peer.bindings.lock().iter().any(|b| {
                        b.shared != 0 && table.iter().any(|a| selected(a) && b.shared == a.shared)
                    })
                {
                    return Err(EOPNOTSUPP);
                }
            }
        }
        for b in table.iter_mut().filter(|b| selected(b)) {
            b.shared = 0;
        }
    }
    Ok(())
}

pub(super) fn shared_parent(table: &[DirectoryBind], path: &str) -> Option<u32> {
    table
        .iter()
        .filter(|b| b.target.as_ref() != path && linux_path_under_rootfs(&b.target, path))
        .max_by_key(|b| b.target.len())
        .map(|b| b.shared)
        .filter(|id| *id != 0)
}

/// Lock the family's participating tables as a single transaction. No
/// filesystem or scheduler operations are allowed in either callback.
fn update<T>(
    ns: &MountNamespace,
    target: &str,
    parent: u32,
    prepare: impl Fn(&[DirectoryBind]) -> Result<T, i32>,
    mut commit: impl FnMut(&mut Vec<DirectoryBind>, T),
) -> Result<(), i32> {
    // A formerly shared subtree can now be private in this table.
    if parent == 0 {
        let mut table = ns.bindings.lock();
        let item = prepare(&table)?;
        commit(&mut table, item);
        return Ok(());
    }
    let members = ns.family.lock();
    let peers: Vec<_> = members
        .iter()
        .filter_map(|p| p.upgrade())
        .filter(|p| p.owner == ns.owner)
        .collect();
    let mut tables = Vec::new();
    let mut found = false;
    for peer in &peers {
        let table = peer.bindings.lock();
        if shared_parent(&table, target) == Some(parent) {
            let item = prepare(&table)?;
            tables.push((table, item));
            found |= peer.id == ns.id;
        }
    }
    if !found {
        return Err(EBUSY);
    }
    for (mut table, item) in tables {
        commit(&mut table, item);
    }
    Ok(())
}

fn pinned_directory(b: &DirectoryBind) -> bool {
    b.ram.is_none()
        && b.source == b.target
        && matches!(b.entry, Some(BindEntry::CoveredDirectory { .. }))
}

pub(super) fn mount_tmpfs(
    ns: &MountNamespace,
    target: &str,
    path: &str,
    volume: &Arc<tmpfs::Volume>,
    source: &str,
) -> Option<Result<(), i32>> {
    let parent = {
        let table = ns.bindings.lock();
        let root = covering(&table, target)?;
        if root.shared == 0 && !pinned_directory(root) {
            return None;
        }
        root.shared
    };
    Some((|| {
        let pin = crate::fs::vfs::file_bind::pin(path.into()).map_err(fs_errno)?;
        require_directory(target)?;
        let shared = if parent == 0 { 0 } else { next_mount_id()? };
        update(
            ns,
            target,
            parent,
            |table| {
                if table.len() == MAX_BINDS {
                    return Err(ENOMEM);
                }
                if table
                    .iter()
                    .any(|b| linux_path_under_rootfs(target, &b.target))
                {
                    return Err(EBUSY);
                }
                if !covering(table, target)
                    .is_some_and(|b| b.shared == parent && pinned_directory(b))
                {
                    return Err(EOPNOTSUPP);
                }
                Ok(DirectoryBind {
                    pin: Arc::new(()),
                    mount_id: next_mount_id()?,
                    shared,
                    source: Arc::from(source),
                    target: Arc::from(target),
                    flags: MS_NOSUID | MS_NODEV | if volume.readonly { MS_RDONLY } else { 0 },
                    ram: Some(volume.clone()),
                    entry: Some(BindEntry::CoveredDirectory { _pin: pin.clone() }),
                })
            },
            |table, item| table.insert(0, item),
        )
    })())
}

/// Named nsfs mounts keep the referenced stack alive even after the
/// creating task switches back. Propagate under shared directory binds.
pub(super) fn mount_network(ns: &MountNamespace, target: &str, id: u32) -> Result<(), i32> {
    let parent = shared_parent(&ns.bindings.lock(), target).unwrap_or(0);
    let path = canonical(target)?;
    if private_mount(&path).is_some() {
        return Err(EOPNOTSUPP);
    }
    let pin = crate::fs::vfs::file_bind::pin(path).map_err(fs_errno)?;
    let st = crate::fs::vfs::lstat(&canonical(target)?).map_err(fs_errno)?;
    if st.is_symlink || st.file_type != crate::fs::file::FileType::Regular {
        return Err(EINVAL);
    }
    let handle = netns::Binding::new(id)?;
    let shared = if parent == 0 { 0 } else { next_mount_id()? };
    update(
        ns,
        target,
        parent,
        |table| {
            if table.len() == MAX_BINDS {
                return Err(ENOMEM);
            }
            if table
                .iter()
                .any(|b| linux_path_under_rootfs(target, &b.target))
            {
                return Err(EBUSY);
            }
            if let Some(b) = covering(table, target) {
                if !pinned_directory(b) || b.shared != parent {
                    return Err(EOPNOTSUPP);
                }
            }
            Ok(DirectoryBind {
                pin: Arc::new(()),
                mount_id: next_mount_id()?,
                shared,
                source: Arc::from(target),
                target: Arc::from(target),
                flags: MS_NOSUID | MS_NODEV | MS_NOEXEC,
                ram: None,
                entry: Some(BindEntry::Network {
                    handle: handle.clone(),
                    _pin: pin.clone(),
                }),
            })
        },
        |table, item| table.insert(0, item),
    )
}

pub(super) fn unmount(
    ns: &MountNamespace,
    path: &str,
    cwd: &str,
    flags: u64,
) -> Option<Result<(), i32>> {
    let parent = shared_parent(&ns.bindings.lock(), path)?;
    if flags == 0 && linux_path_under_rootfs(path, cwd) {
        return Some(Err(EBUSY));
    }
    let mut retired = Vec::new();
    let result = update(
        ns,
        path,
        parent,
        |table| {
            let pos = table
                .iter()
                .rposition(|b| b.target.as_ref() == path)
                .ok_or(EINVAL)?;
            if flags == 0 && table[pos].ram.as_ref().is_some_and(|v| v.quota.busy()) {
                return Err(EBUSY);
            }
            if table
                .iter()
                .any(|b| b.target.as_ref() != path && linux_path_under_rootfs(path, &b.target))
            {
                return Err(EBUSY);
            }
            Ok(pos)
        },
        |table, pos| retired.push(table.remove(pos)),
    );
    drop(retired);
    Some(result)
}
