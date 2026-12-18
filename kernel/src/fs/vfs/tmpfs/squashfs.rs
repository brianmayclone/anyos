//! Eager, immutable SquashFS 4.0 views. A successful mount is independent
//! of later writes to the original regular file. Build privately, charge the
//! same global page/inode pools as tmpfs and publish only a complete tree.
use super::*;
use core::sync::atomic::AtomicBool;

// Use the native Rust codecs directly. Kernel code must never invoke the
// dynamic userspace libzip client or depend on a host extractor.
#[path = "../../../../../libs/libzip/src/crc32.rs"]
mod crc32;
#[path = "../../../../../libs/libzip/src/deflate.rs"]
mod deflate;
#[path = "../../../../../libs/libzip/src/inflate.rs"]
mod inflate;
#[path = "../../../../../libs/libzip_client/src/squashfs.rs"]
mod parser;
#[path = "../../../../../libs/libzip/src/xz.rs"]
mod xz;
#[path = "../../../../../libs/libzip/src/zlib.rs"]
mod zlib;
use xz::xz_decompress_with_limit as unxz_bounded;
use zlib::zlib_decompress_with_limit as inflate_bounded;

const MAX_FILE: usize = 4 << 20;
const MAX_VOLUME: usize = 16 << 20;
const MAX_ENTRIES: usize = 256;

// Bound temporary codec buffers independently of the resident inode pool.
// A concurrent request gets EBUSY. Never hold a lock across source I/O.
static DECODING: AtomicBool = AtomicBool::new(false);
struct Decode;
impl Drop for Decode {
    fn drop(&mut self) {
        DECODING.store(false, Ordering::Release);
    }
}

pub(crate) fn load(source: &str) -> Result<Arc<Volume>, FsError> {
    if lstat(source)?.file_type != FileType::Regular {
        return Err(FsError::InvalidPath);
    }
    let fd = open(source, FileFlags::READ_ONLY)?;
    let result = load_fd(fd);
    close(fd)?;
    result
}

pub(crate) fn load_fd(fd: FileDescriptor) -> Result<Arc<Volume>, FsError> {
    if DECODING.swap(true, Ordering::Acquire) {
        return Err(FsError::Busy);
    }
    let _guard = Decode;
    let (kind, size, _, _) = fstat(fd)?;
    if kind != FileType::Regular || size > MAX_VOLUME as u64 {
        return Err(FsError::InvalidPath);
    }
    let volume = Volume::allocate(0, MAX_VOLUME, MAX_ENTRIES, true, Backing::SquashFs)?;
    let mut budget = 32 << 20;
    let read = |offset, buf: &mut [u8]| {
        if buf.len() > budget {
            return false;
        }
        budget -= buf.len();
        matches!(read_at(fd, offset, buf), Ok(n) if n == buf.len())
    };
    let mut failure = FsError::InvalidPath;
    parser::walk(
        read,
        size,
        MAX_ENTRIES,
        MAX_FILE,
        |parent, name, mode, mtime, content| {
            let directory = content.is_none();
            let kind = if directory {
                FileType::Directory
            } else {
                FileType::Regular
            };
            // Mount-owner credentials. Never import setid bits or grant execute
            // access to programs supplied by a package.
            let mode = encode_mode(mode & if directory { 0o555 } else { 0o444 }, directory);
            let mut tree = volume.tree.lock();
            let node = if name.is_empty() {
                tree.entries[0].node.clone()
            } else {
                let parent_ino = tree.entries[parent].node.ino;
                if tree.find(parent_ino, name).is_some() {
                    return Err("duplicate entry");
                }
                let node = Node::new(&volume.quota, tree.next, kind, mode, None).map_err(|e| {
                    failure = e;
                    "inode quota exceeded"
                })?;
                tree.next += 1;
                tree.entries.push(Entry {
                    parent: parent_ino,
                    name: String::from(name),
                    node: node.clone(),
                });
                node
            };
            drop(tree);
            let mut data = node.data.lock();
            data.mode = mode;
            data.times.mtime = mtime;
            data.times.mtime_nsec = 0;
            if let Some(bytes) = content {
                data.resize(&volume.quota, bytes.len() as u64)
                    .map_err(|e| {
                        failure = e;
                        "page quota exceeded"
                    })?;
                match &mut data.storage {
                    Storage::Bytes(pages) => {
                        for (page, block) in pages.iter_mut().zip(bytes.chunks(PAGE)) {
                            page[..block.len()].copy_from_slice(block);
                        }
                    }
                    #[cfg(target_arch = "x86_64")]
                    Storage::Shared(_) => return Err("unexpected shared pages"),
                }
            }
            Ok(())
        },
    )
    .map_err(|_| failure)?;
    Ok(volume)
}

// Native global mounts are separate from private LXE namespace bindings.
static NATIVE: Mutex<Vec<(String, Arc<Volume>)>> = Mutex::new(Vec::new());
static ACTIVE: AtomicBool = AtomicBool::new(false);

pub(crate) fn route(path: &str) -> Option<Route> {
    if !ACTIVE.load(Ordering::Acquire) || !path.starts_with("/mnt/") {
        return None;
    }
    for (target, volume) in NATIVE.lock().iter() {
        if let Some(rest) = path.strip_prefix(target.as_str()) {
            if rest.is_empty() || rest.starts_with('/') {
                return Some(Route::Ram(
                    volume.clone(),
                    String::from(if rest.is_empty() { "/" } else { rest }),
                ));
            }
        }
    }
    None
}

pub(crate) fn mount(target: &str, source: &str) -> Result<(), FsError> {
    if scheduler::current_thread_uid() != 0 {
        return Err(FsError::PermissionDenied);
    }
    let name = target.strip_prefix("/mnt/").ok_or(FsError::InvalidPath)?;
    if matches!(name, "" | "." | "..")
        || name.contains('/')
        || !source.starts_with('/')
        || lstat(target)?.is_symlink
        || !read_dir(target)?.is_empty()
    {
        return Err(FsError::InvalidPath);
    }
    let image = load(source)?;
    let state = vfs_lock();
    if state
        .as_ref()
        .ok_or(FsError::IoError)?
        .mount_points
        .iter()
        .any(|mp| mp.path == target)
    {
        return Err(FsError::AlreadyExists);
    }
    let mut table = NATIVE.lock();
    if table.len() >= 16 || table.iter().any(|(path, _)| path == target) {
        return Err(FsError::Busy);
    }
    table.push((String::from(target), image));
    ACTIVE.store(true, Ordering::Release);
    Ok(())
}

pub(crate) fn unmount(target: &str) -> Option<Result<(), FsError>> {
    if !ACTIVE.load(Ordering::Acquire) {
        return None;
    }
    let uid = scheduler::current_thread_uid();
    let mut table = NATIVE.lock();
    let i = table.iter().position(|(path, _)| path == target)?;
    if uid != 0 {
        return Some(Err(FsError::PermissionDenied));
    }
    if table[i].1.quota.busy() {
        return Some(Err(FsError::Busy));
    }
    let removed = table.swap_remove(i);
    ACTIVE.store(!table.is_empty(), Ordering::Release);
    drop(table);
    drop(removed);
    Some(Ok(()))
}

pub(crate) fn list() -> Vec<(String, &'static str, u32)> {
    NATIVE
        .lock()
        .iter()
        .map(|(p, v)| (p.clone(), "squashfs", v.quota.dev))
        .collect()
}
