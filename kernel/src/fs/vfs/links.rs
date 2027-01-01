//! Hard links on exFAT volumes, see `fs::exfat::links`.
//!
//! A lookup of such a name reports the object that holds the content. The
//! operations below repeat themselves on the object's path, so that open
//! descriptions of all names share one path, their locks and their size.
//! `OpenFile::link` keeps the name for everything that programs can see.
use super::*;
use crate::fs::exfat::links as store;

/// The name through which a description reached its object.
#[derive(Clone)]
pub(crate) struct LinkName {
    pub path: String,
    /// Removed or replaced. It must not be used to find the file again.
    pub gone: bool,
}

impl OpenFile {
    /// The path that the program used to open the file.
    pub(super) fn name(&self) -> &str {
        self.link.as_ref().map_or(&self.path, |link| &link.path)
    }

    pub(super) fn name_gone(&self) -> bool {
        self.link.as_ref().map_or(self.path_retired, |link| link.gone)
    }
}

/// Mount path of the exFAT volume that serves this path. Empty for the root.
pub(super) fn volume(state: &VfsState, path: &str) -> Option<(String, Arc<ExFatFsDriver>)> {
    match find_submount(path, &state.mount_points) {
        Some((mount, _, FsType::ExFat)) => state.mounted_exfat.iter()
            .find(|(p, _)| p == mount)
            .map(|(p, driver)| (p.clone(), Arc::clone(driver))),
        Some(_) => None,
        None => state.exfat_fs.as_ref().map(|driver| (String::new(), Arc::clone(driver))),
    }
}

/// The owner that a program sees. FAT, NTFS and ISO store none, and on an
/// exFAT disk from another computer nobody has set one. There the caller
/// stands in for root, otherwise programs such as Git refuse the user's files.
pub(crate) fn shown_owner(path: &str, owner: u16, caller: u16) -> u16 {
    if owner != 0 || caller == 0 {
        return owner;
    }
    let volume = vfs_lock().as_ref().and_then(|state| volume(state, path));
    if stores_owners(volume.as_ref().map(|(mount, _)| mount.as_str())) { owner } else { caller }
}

/// For the exFAT volume mounted there, None on other file systems
pub(super) fn stores_owners(mount: Option<&str>) -> bool {
    mount.is_some_and(str::is_empty)
}

/// Run an operation on a path, or on the object that the path names.
pub(super) fn following<T>(
    path: &str, op: impl Fn(&str) -> Result<T, FsError>,
) -> Result<T, FsError> {
    match op(path) {
        Err(FsError::HardLink(id)) => {
            let (mut object, _) = volume(vfs_lock().as_ref().ok_or(FsError::IoError)?, path)
                .ok_or(FsError::IoError)?;
            object.push_str(&store::object_path(id));
            op(&object)
        }
        result => result,
    }
}

/// Whether the path is a file in the hidden store.
pub(super) fn object(path: &str) -> bool {
    store::hidden(path) && store::object_id(path).is_some()
}

/// Number of the object and its names, if this path is a hard link.
pub(crate) fn info(path: &str) -> Option<(u32, u32)> {
    if !store::any() {
        return None;
    }
    let route = tmpfs::route(path);
    let path = route.backing(path).ok()?;
    let plan = prepare_detached_stat(path, true)?;
    let DetachedStatBackend::ExFat(driver) = &plan.backend else { return None };
    let fs = driver.lock_inner();
    match resolve_exfat_path(&fs, plan.path, true) {
        Err(FsError::HardLink(id)) => Some((id, fs.link_count(id).ok()?)),
        _ => None,
    }
}

/// The same for an open file, even if its name was removed.
pub(crate) fn fd_info(slot: FileDescriptor) -> Option<(u32, u32)> {
    if !store::any() {
        return None;
    }
    let (id, driver) = {
        let vfs = vfs_lock();
        let state = vfs.as_ref()?;
        let file = state.open_files.get(slot as usize)?.as_ref()?;
        file.link.as_ref()?;
        (store::object_id(&file.path)?, volume(state, &file.path)?.1)
    };
    let count = driver.lock_inner().link_count(id).unwrap_or(0);
    Some((id, count))
}

/// Names that an open file still has, if that is not simply one.
pub(crate) fn fd_names(slot: FileDescriptor) -> Option<u32> {
    // Files that live in memory were removed or never had a name.
    #[cfg(target_arch = "x86_64")]
    if super::shm::get(slot).is_some() {
        return Some(0);
    }
    fd_info(slot).map(|(_, names)| names)
}

/// Let open descriptions follow a file that `move_to_store` made an object.
fn object_moved(old: &str, id: u32, shard: u32) -> Result<(), FsError> {
    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;
    let (mut object, _) = volume(state, old).ok_or(FsError::IoError)?;
    object.push_str(&store::object_path(id));
    #[cfg(target_arch = "x86_64")]
    file_pages::renamed(old, &object);
    for file in state.open_files.iter_mut().flatten() {
        if matches!(file.fs_id, 3 | 6) && !file.path_retired && file.link.is_none()
            && file.path.eq_ignore_ascii_case(old)
        {
            let name = core::mem::replace(&mut file.path, object.clone());
            file.link = Some(LinkName { path: name, gone: false });
            file.parent_cluster = shard;
        }
    }
    Ok(())
}

/// Make an open file outlive its name, which the caller deletes next. The
/// object without names is released by `maintain` after the last close.
/// `NotSupported` means that the volume has no such objects.
pub(super) fn keep_open(path: &str) -> Result<(), FsError> {
    sync_open_exfat_path(path, Reach::Others)?;
    let Some(DetachedStat { backend: DetachedStatBackend::ExFat(driver), path: relative, .. })
        = prepare_detached_stat(path, false) else { return Err(FsError::NotSupported) };
    let (parent, name) = split_parent_name(relative)?;
    let _gate = extent::gate(path);
    let moved = {
        let mut fs = driver.lock_inner();
        let dir = path::write_parent(&fs, parent, name)?;
        fs.move_to_store(crate::fs::exfat::decode_inode(dir.inode).0, name)?
    };
    match moved {
        Some((id, shard)) => object_moved(path, id, shard),
        None => Ok(()),
    }
}

/// Give a file one more name. `NotSupported` means that these two paths can
/// not share a file: other volumes and formats, or different protection.
pub(crate) fn create(old: &str, new: &str) -> Result<(), FsError> {
    crate::task::confinement::link(new)?;
    let routes = (tmpfs::route(old), tmpfs::route(new));
    if matches!(routes.0, tmpfs::Route::Ram(..)) || matches!(routes.1, tmpfs::Route::Ram(..)) {
        return Err(FsError::NotSupported);
    }
    let (old, new) = (routes.0.writable(old)?, routes.1.writable(new)?);
    // A grant for protected files must not outlive the operation through a
    // name in an unrestricted directory.
    if !protected::same_scope(old, new) {
        return Err(FsError::NotSupported);
    }
    protected::change(old)?;
    protected::change(new)?;
    super::foreign::link(old, new)?;
    if esp::volume(old).is_some() || esp::volume(new).is_some() {
        return Err(FsError::NotSupported);
    }
    let _change = file_bind::changing(new, None)?;
    sync_open_exfat_path(old, Reach::Others)?;
    let (from, to) = (prepare_detached_stat(old, false), prepare_detached_stat(new, false));
    let (
        Some(DetachedStat { backend: DetachedStatBackend::ExFat(driver), path: from, .. }),
        Some(DetachedStat { backend: DetachedStatBackend::ExFat(other), path: to, .. }),
    ) = (from, to) else { return Err(FsError::NotSupported) };
    if !Arc::ptr_eq(&driver, &other) {
        return Err(FsError::NotSupported);
    }
    let parent = |fs: &ExFatFs, path: &str, name: &str| {
        let dir = path::write_parent(fs, path, name)?;
        match dir.file_type {
            FileType::Directory => Ok(crate::fs::exfat::decode_inode(dir.inode).0),
            _ => Err(FsError::NotADirectory),
        }
    };
    let (old_parent, old_name) = split_parent_name(from)?;
    let (new_parent, new_name) = split_parent_name(to)?;
    let gate = extent::gate(old);
    let moved = {
        let mut fs = driver.lock_inner();
        let target = parent(&fs, new_parent, new_name)?;
        match fs.lookup_in_dir(target, new_name) {
            Err(FsError::NotFound) => {}
            Ok(_) | Err(FsError::HardLink(_)) => return Err(FsError::AlreadyExists),
            Err(e) => return Err(e),
        }
        fs.folder_for_new(&path::write_parent(&fs, new_parent, new_name)?, new_name)?;
        let source = parent(&fs, old_parent, old_name)?;
        fs.move_to_store(source, old_name)?
    };
    if let Some((id, shard)) = moved {
        object_moved(old, id, shard)?;
    }
    drop(gate);
    let mut fs = driver.lock_inner();
    let source = parent(&fs, old_parent, old_name)?;
    let target = parent(&fs, new_parent, new_name)?;
    fs.add_name(source, old_name, target, new_name)
}

/// A name was deleted. Descriptions keep the object.
pub(super) fn name_deleted(state: &mut VfsState, path: &str) {
    for link in state.open_files.iter_mut().flatten().filter_map(|file| file.link.as_mut()) {
        if link.path.eq_ignore_ascii_case(path) {
            link.gone = true;
        }
    }
}

/// Follow a rename of a name or of one of its parent directories.
pub(super) fn name_moved(file: &mut OpenFile, old: &str, new: &str) {
    let Some(link) = file.link.as_mut() else { return };
    if link.gone {
        return;
    }
    if link.path == old {
        link.path = String::from(new);
    } else if link.path == new {
        link.gone = true;
    } else if let Some(rest) = link.path.strip_prefix(old).filter(|rest| rest.starts_with('/')) {
        link.path = alloc::format!("{new}{rest}");
    }
}

/// Object of a backing path whose last component is not followed.
fn object_of(path: &str) -> Option<(Arc<ExFatFsDriver>, u32)> {
    let plan = prepare_detached_stat(path, false)?;
    match (execute_detached_stat(&plan), plan.backend) {
        (Err(FsError::HardLink(id)), DetachedStatBackend::ExFat(driver)) => Some((driver, id)),
        _ => None,
    }
}

/// Decide a rename that involves a hard link. POSIX requires that nothing
/// happens between two names of one file. A shared file must not get a name
/// with a different protection.
pub(super) fn rename(old: &str, new: &str) -> Option<Result<(), FsError>> {
    if !store::any() {
        return None;
    }
    let (driver, id) = object_of(old)?;
    if !protected::same_scope(old, new) {
        return Some(Err(FsError::NotSupported));
    }
    let (other, target) = object_of(new)?;
    let same = Arc::ptr_eq(&driver, &other) && id == target && !old.eq_ignore_ascii_case(new);
    same.then_some(Ok(()))
}

/// Delete objects whose last name is gone, once no program uses them. With
/// `settle`, also record that the volume needs no check on the next mount.
pub(super) fn maintain(settle: bool) {
    let volumes: Vec<_> = {
        let vfs = vfs_lock();
        let Some(state) = vfs.as_ref() else { return };
        state.exfat_fs.iter().map(|driver| (String::new(), Arc::clone(driver)))
            .chain(state.mounted_exfat.iter().map(|(p, driver)| (p.clone(), Arc::clone(driver))))
            .collect()
    };
    for (mount, driver) in volumes {
        versions::release_closed(&mount, &driver);
        if !store::any() {
            continue;
        }
        let mut ids = driver.lock_inner().orphans().to_vec();
        if !ids.is_empty() {
            let vfs = vfs_lock();
            let Some(state) = vfs.as_ref() else { return };
            // Compare paths: a file that is just being opened has no `link` yet.
            for file in state.open_files.iter().flatten() {
                if let Some(id) = file.path.strip_prefix(mount.as_str())
                    .filter(|rest| rest.starts_with('/') && rest.matches('/').count() == 3)
                    .and_then(store::object_id)
                {
                    ids.retain(|&other| other != id);
                }
            }
        }
        let mut fs = driver.lock_inner();
        let mut result = if ids.is_empty() { Ok(()) } else { fs.release_objects(&ids) };
        if settle && result.is_ok() {
            result = fs.settle_links();
        }
        if let Err(e) = result {
            crate::serial_println!("exFAT: linked files on '{}/' not settled: {:?}", mount, e);
        }
    }
}
