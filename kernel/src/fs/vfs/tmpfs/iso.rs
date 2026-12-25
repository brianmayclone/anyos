//! ISO files as volumes in /Volumes. The folders are read once when the image
//! is opened and checked by libiso, the content comes from the file when it is
//! needed. An image is only visible to the user who opened it, because the
//! file can be private.
use super::*;
use core::sync::atomic::AtomicBool;
use libiso::{Kind, Part};

pub(super) const MOST_ENTRIES: usize = 65_536;
pub(super) const MOST_INODES: usize = 2 * MOST_ENTRIES;
const MOST_IMAGES: usize = 32;
const MOST_IMAGES_OF_USER: usize = 8;
/// Programs that ask for a whole file at once.
const MOST_AT_ONCE: usize = 1 << 30;
pub(super) static INODES: AtomicUsize = AtomicUsize::new(0);

/// The open ISO file.
struct Source {
    fd: FileDescriptor,
    size: u64,
}

impl Drop for Source {
    fn drop(&mut self) {
        let _ = close(self.fd);
    }
}

impl Source {
    fn open(path: &str) -> Result<Self, FsError> {
        let mut source = Source { fd: open(path, FileFlags::READ_ONLY)?, size: 0 };
        let (kind, size, _, _) = fstat(source.fd)?;
        if kind != FileType::Regular {
            return Err(FsError::InvalidPath);
        }
        source.size = size;
        Ok(source)
    }

    fn fill(&self, at: u64, buf: &mut [u8]) -> bool {
        let mut done = 0;
        while done < buf.len() {
            match read_at(self.fd, at + done as u64, &mut buf[done..]) {
                Ok(n) if n > 0 => done += n,
                _ => return false,
            }
        }
        true
    }
}

/// A file in an image. Only the table of volumes keeps the ISO file open:
/// closing it takes the lock of the file system, and the last reference to a
/// file here can go away while that lock is held.
#[derive(Clone)]
pub(super) struct File {
    source: alloc::sync::Weak<Source>,
    parts: Arc<[Part]>,
    len: usize,
}

impl File {
    pub(super) fn read(&self, offset: u64, buf: &mut [u8]) -> Result<usize, FsError> {
        let source = self.source.upgrade().ok_or(FsError::IoError)?;
        libiso::read_file(|at, buf| source.fill(at, buf), &self.parts, offset, buf).map_err(|_| FsError::IoError)
    }

    pub(super) fn read_all(&self) -> Result<Vec<u8>, FsError> {
        if self.len > MOST_AT_ONCE {
            return Err(FsError::NoSpace);
        }
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(self.len).map_err(|_| FsError::NoSpace)?;
        bytes.resize(self.len, 0);
        let n = self.read(0, &mut bytes)?;
        bytes.truncate(n);
        Ok(bytes)
    }
}

struct Mounted {
    path: String,
    volume: Arc<Volume>,
    owner: u16,
    source: Arc<Source>,
}

static MOUNTED: Mutex<Vec<Mounted>> = Mutex::new(Vec::new());
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// One image at a time, this bounds the memory for reading folders.
static OPENING: AtomicBool = AtomicBool::new(false);

struct Opening;

impl Opening {
    fn begin() -> Result<Self, FsError> {
        if OPENING.swap(true, Ordering::Acquire) { Err(FsError::Busy) } else { Ok(Opening) }
    }
}

impl Drop for Opening {
    fn drop(&mut self) {
        OPENING.store(false, Ordering::Release);
    }
}

/// An ISO file is named by its path, a drive by its name in /dev.
pub(crate) fn is_file(device: &str) -> bool {
    device.starts_with('/') && !device.starts_with("//") && !device.starts_with("/dev/")
}

fn build(source: &Arc<Source>) -> Result<Arc<Volume>, FsError> {
    // Small computers have less room for names.
    let most = MOST_ENTRIES.min(crate::memory::physical::total_frames() / 8);
    let index = libiso::index(|at, buf| source.fill(at, buf), source.size, most).map_err(|e| match e {
        libiso::Error::Unknown => FsError::NotSupported,
        libiso::Error::Damaged => FsError::IoError,
        libiso::Error::TooLarge => FsError::NoSpace,
    })?;
    let folder = encode_mode(0o500, true);
    let volume = Volume::allocate(folder, (source.size as usize).max(1), MOST_ENTRIES, true, Backing::Iso)?;
    volume.quota.pages.store(volume.quota.max_pages, Ordering::Release);
    let mut entries = Vec::new();
    entries.try_reserve_exact(index.items.len()).map_err(|_| FsError::NoSpace)?;
    for (at, item) in index.items.into_iter().enumerate() {
        let size = item.size() as usize;
        let (kind, mode, link) = match &item.kind {
            Kind::Folder => (FileType::Directory, folder, None),
            Kind::File(_) => (FileType::Regular, encode_mode(0o400, false), None),
            Kind::Link(target) => (FileType::Regular, encode_mode(0o400, false), Some(target.as_str())),
        };
        // The top folder has number 1, the first item number 2.
        let node = Node::new(&volume.quota, at as u32 + 2, kind, mode, link)?;
        {
            let mut data = node.data.lock();
            data.times = FileTimes { atime: item.modified, mtime: item.modified, mtime_nsec: 0 };
            if let Kind::File(parts) = item.kind {
                data.len = size;
                data.storage = Storage::Disc(File { source: Arc::downgrade(source), parts: parts.into(), len: size });
            }
        }
        entries.push(Entry { parent: item.parent as u32 + 1, name: item.name, node });
    }
    entries.sort_unstable_by(|a, b| a.parent.cmp(&b.parent).then_with(|| a.name.cmp(&b.name)));
    volume.tree.lock().entries.append(&mut entries);
    Ok(volume)
}

/// Names of drives and private shares are not for images.
fn allowed(name: &str) -> bool {
    let drive = name.get(..4).is_some_and(|start| start.eq_ignore_ascii_case("disk"))
        && name[4..].starts_with(|c: char| c.is_ascii_digit());
    !drive && !name.starts_with("SMB-private-") && !matches!(name, "" | "." | "..")
        && !name.contains(|c: char| c == '/' || c.is_control())
}

/// Everybody may open the images that they can read.
pub(crate) fn mount(target: &str, path: &str) -> Result<(), FsError> {
    if !target.strip_prefix("/Volumes/").is_some_and(allowed) {
        return Err(FsError::InvalidPath);
    }
    let owner = scheduler::current_thread_uid();
    let _opening = Opening::begin()?;
    let source = Arc::new(Source::open(path)?);
    let volume = build(&source)?;
    if vfs_lock().as_ref().ok_or(FsError::IoError)?.mount_points.iter().any(|mp| on_volume(target, &mp.path) && mp.path != "/") {
        return Err(FsError::AlreadyExists);
    }
    let mut mounted = MOUNTED.lock();
    if mounted.iter().any(|image| image.path.eq_ignore_ascii_case(target)) {
        return Err(FsError::AlreadyExists);
    }
    if mounted.len() >= MOST_IMAGES || mounted.iter().filter(|image| image.owner == owner).count() >= MOST_IMAGES_OF_USER {
        return Err(FsError::TooManyOpenFiles);
    }
    mounted.push(Mounted { path: String::from(target), volume, owner, source });
    ACTIVE.store(true, Ordering::Release);
    Ok(())
}

pub(crate) fn unmount(target: &str) -> Option<Result<(), FsError>> {
    if !ACTIVE.load(Ordering::Acquire) {
        return None;
    }
    let uid = scheduler::current_thread_uid();
    let mut mounted = MOUNTED.lock();
    let at = mounted.iter().position(|image| image.path == target)?;
    if uid != 0 && uid != mounted[at].owner {
        return Some(Err(FsError::PermissionDenied));
    }
    if mounted[at].volume.quota.busy() {
        return Some(Err(FsError::Busy));
    }
    let image = mounted.swap_remove(at);
    ACTIVE.store(!mounted.is_empty(), Ordering::Release);
    // Closing the file needs the lock of the file system.
    drop(mounted);
    drop(image.volume);
    drop(image.source);
    Some(Ok(()))
}

pub(crate) fn route(path: &str) -> Option<Route> {
    if !ACTIVE.load(Ordering::Acquire) || !path.starts_with("/Volumes/") {
        return None;
    }
    let mounted = MOUNTED.lock();
    let image = mounted.iter().find(|image| on_volume(path, &image.path))?;
    let rest = &path[image.path.len()..];
    Some(Route::Ram(image.volume.clone(), String::from(if rest.is_empty() { "/" } else { rest })))
}

pub(crate) fn list(uid: u16) -> Vec<(String, &'static str, u32)> {
    MOUNTED.lock().iter()
        .filter(|image| uid == 0 || uid == image.owner)
        .map(|image| (image.path.clone(), "iso9660", image.volume.quota.dev))
        .collect()
}
