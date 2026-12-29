//! ISO files as volumes in /Volumes, and the disc in a drive. The folders are
//! read once when it is opened and checked by libiso, the content comes from
//! the file or the drive when it is needed. An image is only visible to the
//! user who opened it, because the file can be private. Everybody reads discs.
use super::*;
#[cfg(target_arch = "x86_64")]
use crate::drivers::storage::optical::Drive;
use crate::sync::finish::{finish, Caller};
use core::sync::atomic::AtomicBool;
use libiso::{Kind, Part};

pub(super) const MOST_ENTRIES: usize = 65_536;
pub(super) const MOST_INODES: usize = 2 * MOST_ENTRIES;
const MOST_IMAGES: usize = 32;
const MOST_IMAGES_OF_USER: usize = 8;
/// Programs that ask for a whole file at once.
const MOST_AT_ONCE: usize = 1 << 30;
pub(super) static INODES: AtomicUsize = AtomicUsize::new(0);

enum Place {
    /// The open ISO file
    File(FileDescriptor),
    #[cfg(target_arch = "x86_64")]
    Disc(Drive, Mutex<Ahead>),
}

/// The piece of the disc that was read last. Seeking is slow, and folders and
/// small reads are mostly next to each other.
#[cfg(target_arch = "x86_64")]
struct Ahead {
    at: u64,
    bytes: Vec<u8>,
}

#[cfg(target_arch = "x86_64")]
const AHEAD: usize = 64 << 10;
#[cfg(target_arch = "x86_64")]
const BLOCK: usize = 2048;
/// The most that is asked of a drive at once
#[cfg(target_arch = "x86_64")]
const MOST_OF_DRIVE: usize = 512 << 10;

struct Source {
    place: Place,
    size: u64,
}

impl Drop for Source {
    fn drop(&mut self) {
        match self.place {
            Place::File(fd) => { let _ = close(fd); }
            #[cfg(target_arch = "x86_64")]
            Place::Disc(..) => {}
        }
    }
}

#[cfg(target_arch = "x86_64")]
fn blocks(drive: Drive, at: u64, buf: &mut [u8]) -> bool {
    let Ok(first) = u32::try_from(at / BLOCK as u64) else { return false };
    // After a change the drive may already hold another disc.
    drive.read(first, (buf.len() / BLOCK) as u32, buf) && !drive.changed()
}

#[cfg(target_arch = "x86_64")]
fn fill_from_disc(drive: Drive, ahead: &Mutex<Ahead>, size: u64, mut at: u64, mut buf: &mut [u8]) -> bool {
    if at.checked_add(buf.len() as u64).is_none_or(|end| end > size) {
        return false;
    }
    while !buf.is_empty() {
        let n = if at % BLOCK as u64 == 0 && buf.len() >= AHEAD {
            let n = buf.len().min(MOST_OF_DRIVE) / BLOCK * BLOCK;
            if !blocks(drive, at, &mut buf[..n]) {
                return false;
            }
            n
        } else {
            let mut ahead = ahead.lock();
            let start = at - at % AHEAD as u64;
            if ahead.at != start || ahead.bytes.is_empty() {
                let mut bytes = core::mem::take(&mut ahead.bytes);
                bytes.resize((size - start).min(AHEAD as u64) as usize, 0);
                if !blocks(drive, start, &mut bytes) {
                    return false;
                }
                *ahead = Ahead { at: start, bytes };
            }
            let kept = &ahead.bytes[(at - start) as usize..];
            let n = kept.len().min(buf.len());
            buf[..n].copy_from_slice(&kept[..n]);
            n
        };
        at += n as u64;
        buf = &mut buf[n..];
    }
    true
}

impl Source {
    #[cfg(target_arch = "x86_64")]
    fn disc(drive: Drive, blocks: u32) -> Self {
        let ahead = Mutex::new(Ahead { at: 0, bytes: Vec::new() });
        Source { place: Place::Disc(drive, ahead), size: u64::from(blocks) * BLOCK as u64 }
    }

    #[cfg(target_arch = "x86_64")]
    fn drive(&self) -> Option<Drive> {
        match self.place {
            Place::Disc(drive, _) => Some(drive),
            Place::File(_) => None,
        }
    }

    fn is_disc(&self) -> bool {
        !matches!(self.place, Place::File(_))
    }

    fn open(path: &str) -> Result<Self, FsError> {
        let fd = open(path, FileFlags::READ_ONLY)?;
        let mut source = Source { place: Place::File(fd), size: 0 };
        let (kind, size, _, _) = fstat(fd)?;
        if kind != FileType::Regular {
            return Err(FsError::InvalidPath);
        }
        source.size = size;
        Ok(source)
    }

    fn fill(&self, at: u64, buf: &mut [u8]) -> bool {
        let fd = match &self.place {
            Place::File(fd) => *fd,
            #[cfg(target_arch = "x86_64")]
            Place::Disc(drive, ahead) => return fill_from_disc(*drive, ahead, self.size, at, buf),
        };
        let mut done = 0;
        while done < buf.len() {
            match read_at(fd, at + done as u64, &mut buf[done..]) {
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
/// One image at a time, this bounds the memory for reading folders. Only
/// threads of the kernel wait here.
static OPENING: Mutex<()> = Mutex::new(());

/// An ISO file is named by its path, a drive by its name in /dev.
pub(crate) fn is_file(device: &str) -> bool {
    device.starts_with('/') && !device.starts_with("//") && !device.starts_with("/dev/")
}

/// Read the image and add it. Reading takes a while, and a program that ends
/// in the middle would leave everything read so far in memory.
fn open_volume(
    path: String,
    owner: u16,
    source: impl FnOnce() -> (Arc<Source>, Option<Arc<Volume>>) + Send + 'static,
) -> Result<(), FsError> {
    let work = move |caller: Caller| {
        let _opening = OPENING.lock();
        let (source, known) = source();
        let volume = known.map_or_else(|| build(&source), Ok)?;
        if caller.gone() {
            crate::serial_println!("ISO: the program ended while its image was read");
            return Err(FsError::NotFound);
        }
        add(Mounted { path, volume, owner, source })
    };
    finish(work).unwrap_or(Err(FsError::Busy))
}

fn build(source: &Arc<Source>) -> Result<Arc<Volume>, FsError> {
    // Small computers have less room for names.
    let most = MOST_ENTRIES.min(crate::memory::physical::total_frames() / 8);
    let index = libiso::index(|at, buf| source.fill(at, buf), source.size, most).map_err(|e| match e {
        libiso::Error::Unknown => FsError::NotSupported,
        libiso::Error::Damaged => FsError::IoError,
        libiso::Error::TooLarge => FsError::NoSpace,
    })?;
    let (folder, file) = if source.is_disc() { (0o555, 0o444) } else { (0o500, 0o400) };
    let (folder, file) = (encode_mode(folder, true), encode_mode(file, false));
    let volume = Volume::allocate(folder, (source.size as usize).max(1), MOST_ENTRIES, true, Backing::Iso)?;
    volume.quota.pages.store(volume.quota.max_pages, Ordering::Release);
    let mut entries = Vec::new();
    entries.try_reserve_exact(index.items.len()).map_err(|_| FsError::NoSpace)?;
    for (at, item) in index.items.into_iter().enumerate() {
        let size = item.size() as usize;
        let (kind, mode, link) = match &item.kind {
            Kind::Folder => (FileType::Directory, folder, None),
            Kind::File(_) => (FileType::Regular, file, None),
            Kind::Link(target) => (FileType::Regular, file, Some(target.as_str())),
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
    // With the rights of the caller
    let source = Arc::new(Source::open(path)?);
    open_volume(String::from(target), owner, move || (source, None))
}

/// The disc in a drive with this many blocks. It can have several places.
#[cfg(target_arch = "x86_64")]
pub(crate) fn mount_disc(target: &str, drive: Drive, blocks: u32, found: bool) -> Result<(), FsError> {
    if !target.starts_with("/mnt/") && !target.starts_with("/Volumes/") {
        return Err(FsError::InvalidPath);
    }
    let owner = if found { mounts::SEAT } else { scheduler::current_thread_uid() };
    open_volume(String::from(target), owner, move || {
        let known = MOUNTED.lock().iter()
            .find(|image| image.source.drive() == Some(drive))
            .map(|image| (image.source.clone(), Some(image.volume.clone())));
        known.unwrap_or_else(|| (Arc::new(Source::disc(drive, blocks)), None))
    })
}

/// The drive whose disc is mounted
#[cfg(target_arch = "x86_64")]
pub(crate) fn drive() -> Option<Drive> {
    MOUNTED.lock().iter().find_map(|image| image.source.drive())
}

pub(crate) fn disc_mounts() -> Vec<String> {
    MOUNTED.lock().iter().filter(|image| image.source.is_disc()).map(|image| image.path.clone()).collect()
}

/// The disc is out of its drive. Its open files give errors from now on.
#[cfg(target_arch = "x86_64")]
pub(crate) fn release(drive: Drive) -> bool {
    let mut mounted = MOUNTED.lock();
    let (gone, kept): (Vec<_>, Vec<_>) = mounted.drain(..).partition(|image| image.source.drive() == Some(drive));
    *mounted = kept;
    ACTIVE.store(!mounted.is_empty(), Ordering::Release);
    drop(mounted);
    !gone.is_empty()
}

fn add(new: Mounted) -> Result<(), FsError> {
    let (target, owner) = (new.path.as_str(), new.owner);
    if vfs_lock().as_ref().ok_or(FsError::IoError)?.mount_points.iter().any(|mp| on_volume(target, &mp.path) && mp.path != "/") {
        return Err(FsError::AlreadyExists);
    }
    let mut mounted = MOUNTED.lock();
    if mounted.iter().any(|image| image.path.eq_ignore_ascii_case(target)) {
        return Err(FsError::AlreadyExists);
    }
    let images = || mounted.iter().filter(|image| !image.source.is_disc());
    if !new.source.is_disc()
        && (images().count() >= MOST_IMAGES || images().filter(|image| image.owner == owner).count() >= MOST_IMAGES_OF_USER)
    {
        return Err(FsError::TooManyOpenFiles);
    }
    mounted.push(new);
    ACTIVE.store(true, Ordering::Release);
    Ok(())
}

pub(crate) fn unmount(target: &str) -> Option<Result<(), FsError>> {
    if !ACTIVE.load(Ordering::Acquire) {
        return None;
    }
    if !MOUNTED.lock().iter().any(|image| image.path == target) {
        return None;
    }
    let (target, uid) = (String::from(target), scheduler::current_thread_uid());
    // Freeing thousands of names takes a while. A program that ends in the
    // middle would leave the rest in memory.
    finish(move |_| remove(&target, uid)).unwrap_or(Some(Err(FsError::Busy)))
}

fn remove(target: &str, uid: u16) -> Option<Result<(), FsError>> {
    let mut mounted = MOUNTED.lock();
    let at = mounted.iter().position(|image| image.path == target)?;
    if !mounts::releases(mounted[at].owner, uid) {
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
    if !ACTIVE.load(Ordering::Acquire) || !(path.starts_with("/Volumes/") || path.starts_with("/mnt/")) {
        return None;
    }
    let mounted = MOUNTED.lock();
    let image = mounted.iter().find(|image| on_volume(path, &image.path))?;
    let rest = &path[image.path.len()..];
    Some(Route::Ram(image.volume.clone(), String::from(if rest.is_empty() { "/" } else { rest })))
}

pub(crate) fn list(uid: u16) -> Vec<(String, &'static str, u32)> {
    MOUNTED.lock().iter()
        .filter(|image| uid == 0 || uid == image.owner || image.source.is_disc())
        .map(|image| {
            // Finder ejects the drive if there is no number.
            let device = if image.source.is_disc() { u32::MAX } else { image.volume.quota.dev };
            (image.path.clone(), "iso9660", device)
        })
        .collect()
}
