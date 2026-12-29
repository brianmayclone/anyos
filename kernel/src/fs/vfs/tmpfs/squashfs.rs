//! Immutable SquashFS 4.0 views. Index bounded directory metadata at mount,
//! then decode only the requested blocks from the compressed snapshot.
use super::*;
use crate::sync::finish::finish;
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

pub(crate) const MAX_VOLUME: usize = 128 << 20;
pub(super) const MAX_ENTRIES: usize = 16_384;
const MAX_FILE: usize = 32 << 20;
const CHUNK: usize = 256 << 10;
static RESIDENT: AtomicUsize = AtomicUsize::new(0);
pub(super) static INODES: AtomicUsize = AtomicUsize::new(0);

/// Keep only the immutable compressed data resident. Split it into chunks
/// to avoid a single large kernel heap request. Reading a file after lazy
/// detach never depends on reopening an image or holding the VFS lock.
pub(super) struct Snapshot {
    chunks: Vec<Vec<u8>>,
    size: usize,
}

impl Drop for Snapshot {
    fn drop(&mut self) {
        RESIDENT.fetch_sub(self.size, Ordering::Release);
    }
}

impl Snapshot {
    fn load(fd: FileDescriptor, size: usize) -> Result<Arc<Self>, FsError> {
        let ram = crate::memory::physical::total_frames().saturating_mul(PAGE);
        charge(&RESIDENT, size, MAX_VOLUME.min(ram / 8))?;
        let mut image = Snapshot {
            chunks: Vec::new(),
            size,
        };
        let mut pos = 0;
        while pos < size {
            let count = (size - pos).min(CHUNK);
            let mut chunk = Vec::new();
            chunk
                .try_reserve_exact(count)
                .map_err(|_| FsError::NoSpace)?;
            chunk.resize(count, 0);
            let mut done = 0;
            while done < count {
                let read = read_at(fd, (pos + done) as u64, &mut chunk[done..])?;
                if read == 0 {
                    return Err(FsError::IoError);
                }
                done += read;
            }
            image.chunks.push(chunk);
            pos += count;
        }
        Ok(Arc::new(image))
    }

    fn copy(&self, offset: u64, buf: &mut [u8]) -> bool {
        if offset > self.size as u64 || buf.len() > self.size - offset as usize {
            return false;
        }
        let mut done = 0;
        while done < buf.len() {
            let pos = offset as usize + done;
            let block = &self.chunks[pos / CHUNK][pos % CHUNK..];
            let n = (buf.len() - done).min(block.len());
            buf[done..done + n].copy_from_slice(&block[..n]);
            done += n;
        }
        true
    }

    pub(super) fn read(&self, inode: u64, start: u64, buf: &mut [u8]) -> Result<usize, FsError> {
        let bytes = parser::read_range(
            |off, b| self.copy(off, b),
            self.size as u64,
            inode,
            MAX_FILE,
            start as usize,
            buf.len(),
        )
        .map_err(|_| FsError::IoError)?;
        buf[..bytes.len()].copy_from_slice(&bytes);
        Ok(bytes.len())
    }
}

// Bound temporary codec buffers independently of the resident inode pool.
// Only threads of the kernel wait here.
static DECODING: Mutex<()> = Mutex::new(());

pub(crate) fn load(source: &str) -> Result<Arc<Volume>, FsError> {
    if lstat(source)?.file_type != FileType::Regular {
        return Err(FsError::InvalidPath);
    }
    let fd = open(source, FileFlags::READ_ONLY)?;
    let file = OpenFile(Some(fd));
    let work = move |_| {
        let result = read_volume(fd);
        file.close()?;
        result
    };
    finish(work).unwrap_or(Err(FsError::Busy))
}

/// Closes the file also if the work with it was refused or not begun.
struct OpenFile(Option<FileDescriptor>);
impl OpenFile {
    fn close(mut self) -> Result<(), FsError> {
        self.0.take().map_or(Ok(()), close)
    }
}
impl Drop for OpenFile {
    fn drop(&mut self) {
        if let Some(fd) = self.0.take() {
            let _ = close(fd);
        }
    }
}

/// `owner` keeps the file open until it is read.
pub(crate) fn load_fd<T: Send + 'static>(fd: FileDescriptor, owner: T) -> Result<Arc<Volume>, FsError> {
    let work = move |_| {
        let result = read_volume(fd);
        drop(owner);
        result
    };
    finish(work).unwrap_or(Err(FsError::Busy))
}

fn read_volume(fd: FileDescriptor) -> Result<Arc<Volume>, FsError> {
    let _decoding = DECODING.lock();
    let (kind, size, _, _) = fstat(fd)?;
    if kind != FileType::Regular || size > MAX_VOLUME as u64 {
        return Err(FsError::InvalidPath);
    }
    let image = Snapshot::load(fd, size as usize)?;
    let volume = Volume::allocate(0, size as usize, MAX_ENTRIES, true, Backing::SquashFs)?;
    volume
        .quota
        .pages
        .store(volume.quota.max_pages, Ordering::Release);
    let mut failure = FsError::InvalidPath;
    parser::walk_index(
        |off, b| image.copy(off, b),
        size,
        MAX_ENTRIES,
        MAX_FILE,
        |item| {
            let directory = item.kind == parser::Kind::Directory;
            // Keep device entries inert. No image-selected major/minor can
            // ever reach devfs. Links are resolved by the caller's own VFS.
            let (kind, bits) = match item.kind {
                parser::Kind::Directory => (FileType::Directory, item.mode & 0o555),
                parser::Kind::File | parser::Kind::Link => (FileType::Regular, item.mode & 0o444),
                parser::Kind::Special => (FileType::Device, 0),
            };
            let mode = encode_mode(bits, directory);
            let mut tree = volume.tree.lock();
            let node = if item.name.is_empty() {
                tree.entries[0].node.clone()
            } else {
                let parent = tree.entries[item.parent].node.ino;
                let node =
                    Node::new(&volume.quota, tree.next, kind, mode, item.link).map_err(|e| {
                        failure = e;
                        "inode quota exceeded"
                    })?;
                tree.next += 1;
                tree.entries
                    .try_reserve(1)
                    .map_err(|_| "insufficient memory")?;
                tree.entries.push(Entry {
                    parent,
                    name: String::from(item.name),
                    node: node.clone(),
                });
                node
            };
            drop(tree);
            let mut data = node.data.lock();
            data.mode = mode;
            data.times.mtime = item.mtime;
            data.times.mtime_nsec = 0;
            if item.kind == parser::Kind::File {
                data.storage = Storage::Squash(image.clone(), item.inode);
                data.len = item.size;
            }
            Ok(())
        },
    )
    .map_err(|_| failure)?;
    // The tree is private until this point. Only now can we change the
    // order of entries. The root (parent 0) remains the first entry.
    {
        let mut tree = volume.tree.lock();
        tree.entries
            .sort_unstable_by(|a, b| a.parent.cmp(&b.parent).then_with(|| a.name.cmp(&b.name)));
        if tree
            .entries
            .windows(2)
            .any(|p| p[0].parent == p[1].parent && p[0].name == p[1].name)
        {
            return Err(FsError::InvalidPath);
        }
    }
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
    if !scheduler::current_thread_is_root() {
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
    if !NATIVE.lock().iter().any(|(path, _)| path == target) {
        return None;
    }
    let (target, uid) = (String::from(target), scheduler::current_thread_uid());
    // As for discs: all of it is freed, also if the program ends meanwhile.
    finish(move |_| remove(&target, uid)).unwrap_or(Some(Err(FsError::Busy)))
}

fn remove(target: &str, uid: u16) -> Option<Result<(), FsError>> {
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
