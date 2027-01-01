//! Private memory filesystems. The namespace owns a directory tree. Open
//! descriptions pin inodes directly, so unlink, rename and lazy unmount never
//! re-open a namesake on the covered volume. Both kinds of references keep
//! the quota alive. No directory entries are added to the global mount table.
use super::*;
use crate::ipc::pty::Instance;
pub(crate) mod iso;
pub(crate) mod squashfs;
pub(crate) mod sysfs;
use crate::{fs::permissions::posix, task::scheduler};
use core::sync::atomic::AtomicUsize;

pub(crate) use posix::{encode as encode_mode, STICKY};

pub(crate) const PAGE: usize = 4096;
// OCI tools request 64 MiB for /dev/shm. Quota is charged lazily and
// cannot exceed the existing shared pool across private tmpfs mounts.
pub(crate) const MAX_BYTES: usize = 64 << 20;
pub(crate) const MAX_NODES: usize = 2048;
const GLOBAL_PAGES: usize = (64 << 20) / PAGE;
const GLOBAL_NODES: usize = 8192;
static PAGES: AtomicUsize = AtomicUsize::new(0);
// POSIX shared memory has a separate pool from private tmpfs mounts.
// Bound each LXE root to 1/8 of RAM and all roots together to 1/4. The
// ceilings below limit kernel metadata even on very large machines.
const SHM_MAX_PAGES: usize = (256 << 20) / PAGE;
static SHM_PAGES: AtomicUsize = AtomicUsize::new(0);
static NODES: AtomicUsize = AtomicUsize::new(0);
static NEXT_DEVICE: AtomicU32 = AtomicU32::new(1);

fn charge(counter: &AtomicUsize, add: usize, limit: usize) -> Result<(), FsError> {
    counter
        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |v| {
            v.checked_add(add).filter(|&n| n <= limit)
        })
        .map(|_| ())
        .map_err(|_| FsError::NoSpace)
}

enum Backing {
    PrivateData,
    Owned(u16, u16),
    Private { strict_atime: bool, devtmpfs: bool, char_devices: bool },
    SharedMemory,
    SquashFs,
    Iso,
    Sysfs,
    Devpts(Instance),
}

pub(crate) struct Quota {
    pub dev: u32,
    pub max_pages: usize,
    pub max_nodes: usize,
    pub noexec: bool,
    shared_pages: bool,
    pub strict_atime: bool,
    /// The volume shows an image and cannot be changed.
    pub squashfs: bool,
    pub iso: bool,
    pub sysfs: bool,
    pub devpts: Option<Instance>,
    pub devtmpfs: bool,
    pub char_devices: bool,
    shared_memory: bool,
    /// Everything belongs to this account, whoever creates it.
    owner: Option<(u16, u16)>,
    open: AtomicUsize,
    pages: AtomicUsize,
    nodes: AtomicUsize,
}

impl Quota {
    fn inode_pool(&self) -> (&'static AtomicUsize, usize) {
        if self.iso {
            (&iso::INODES, iso::MOST_INODES)
        } else if self.squashfs {
            (&squashfs::INODES, 2 * squashfs::MAX_ENTRIES)
        } else {
            (&NODES, GLOBAL_NODES)
        }
    }

    fn pool(&self) -> (&'static AtomicUsize, usize) {
        if self.shared_memory {
            (&SHM_PAGES, self.max_pages * 2)
        } else {
            (&PAGES, GLOBAL_PAGES)
        }
    }

    pub fn busy(&self) -> bool {
        self.open.load(Ordering::Acquire) != 0 || self.devpts.is_some_and(Instance::busy)
    }

    pub fn free_pages(&self) -> usize {
        self.max_pages
            .saturating_sub(self.pages.load(Ordering::Acquire))
    }

    pub fn free_nodes(&self) -> usize {
        self.max_nodes
            .saturating_sub(self.nodes.load(Ordering::Acquire))
    }

    fn release(&self, n: usize) {
        self.pages.fetch_sub(n, Ordering::Release);
        self.pool().0.fetch_sub(n, Ordering::Release);
    }
}

enum Storage {
    Squash(Arc<squashfs::Snapshot>, u64),
    Disc(iso::File),
    Bytes(Vec<Vec<u8>>),
    #[cfg(target_arch = "x86_64")]
    Shared(shm::Object),
}

impl Storage {
    fn new(_mappable: bool) -> Self {
        #[cfg(target_arch = "x86_64")]
        if _mappable {
            return Self::Shared(shm::Object::empty());
        }
        Self::Bytes(Vec::new())
    }

    fn resize(&mut self, len: usize) -> Result<(), FsError> {
        let pages = match self {
            Self::Squash(..) | Self::Disc(_) => return Err(FsError::ReadOnly),
            Self::Bytes(pages) => pages,
            #[cfg(target_arch = "x86_64")]
            Self::Shared(object) => return object.resize(len as u64),
        };
        let old = pages.len();
        let wanted = len.div_ceil(PAGE);
        if wanted > old {
            pages.try_reserve_exact(wanted - old).map_err(|_| FsError::NoSpace)?;
            for _ in old..wanted {
                let mut page = Vec::new();
                if page.try_reserve_exact(PAGE).is_err() {
                    pages.truncate(old);
                    pages.shrink_to_fit();
                    return Err(FsError::NoSpace);
                }
                page.resize(PAGE, 0);
                pages.push(page);
            }
        } else {
            pages.truncate(wanted);
            pages.shrink_to_fit();
            if len % PAGE != 0 {
                pages[len / PAGE][len % PAGE..].fill(0);
            }
        }
        Ok(())
    }
}

struct Data {
    storage: Storage,
    len: usize,
    mode: u16,
    times: FileTimes,
}

fn now() -> FileTimes {
    let ns = crate::time::wall_clock_unix_ns();
    FileTimes {
        atime: (ns / 1_000_000_000) as u32,
        mtime: (ns / 1_000_000_000) as u32,
        mtime_nsec: (ns % 1_000_000_000) as u32,
    }
}

impl Data {
    // tmpfs has mtime but no separate ctime. Refresh relative access times
    // after modification or once a day, strictatime on every access.
    fn accessed(&mut self, strict: bool) {
        let t = now().atime;
        if strict || self.times.atime <= self.times.mtime
            || t.saturating_sub(self.times.atime) >= 86400
        {
            self.times.atime = t;
        }
    }

    fn resize(&mut self, quota: &Quota, len: u64) -> Result<(), FsError> {
        if len > (quota.max_pages * PAGE) as u64 {
            return Err(FsError::NoSpace);
        }
        let len = len as usize;
        let old = self.len.div_ceil(PAGE);
        let wanted = len.div_ceil(PAGE);
        if wanted > old {
            let add = wanted - old;
            charge(&quota.pages, add, quota.max_pages)?;
            let (counter, limit) = quota.pool();
            if let Err(e) = charge(counter, add, limit) {
                quota.pages.fetch_sub(add, Ordering::Release);
                return Err(e);
            }
        }
        if let Err(e) = self.storage.resize(len) {
            quota.release(wanted.saturating_sub(old));
            return Err(e);
        }
        if wanted < old {
            quota.release(old - wanted);
        }
        self.len = len;
        self.modified();
        Ok(())
    }

    fn modified(&mut self) {
        self.times = FileTimes {
            atime: self.times.atime,
            ..now()
        };
    }

    fn read(&self, start: u64, buf: &mut [u8]) -> Result<usize, FsError> {
        let pages = match &self.storage {
            Storage::Squash(image, inode) => return image.read(*inode, start, buf),
            // Read without the lock, see `Node::disc`.
            Storage::Disc(_) => return Err(FsError::IoError),
            Storage::Bytes(pages) => pages,
            #[cfg(target_arch = "x86_64")]
            Storage::Shared(object) => {
                // SAFETY: the slice owns the writable buffer throughout the copy.
                return unsafe { object.transfer(start, buf.as_mut_ptr(), buf.len(), false) };
            }
        };
        let n = buf.len().min(self.len.saturating_sub(start as usize));
        let mut done = 0;
        while done < n {
            let pos = start as usize + done;
            let len = (n - done).min(PAGE - pos % PAGE);
            buf[done..done + len]
                .copy_from_slice(&pages[pos / PAGE][pos % PAGE..pos % PAGE + len]);
            done += len;
        }
        Ok(n)
    }
}

pub(crate) struct Node {
    pub quota: Arc<Quota>,
    pub ino: u32,
    rdev: AtomicU32,
    links: AtomicU32,
    kind: FileType,
    uid: u16,
    gid: u16,
    link: Option<String>,
    data: Mutex<Data>,
}

impl Drop for Node {
    fn drop(&mut self) {
        if !self.quota.squashfs {
            self.quota.release(self.data.lock().len.div_ceil(PAGE));
        }
        self.quota.nodes.fetch_sub(1, Ordering::Release);
        self.quota.inode_pool().0.fetch_sub(1, Ordering::Release);
    }
}

impl Node {
    fn new(
        quota: &Arc<Quota>,
        ino: u32,
        kind: FileType,
        mode: u16,
        link: Option<&str>,
    ) -> Result<Arc<Self>, FsError> {
        charge(&quota.nodes, 1, quota.max_nodes)?;
        let (counter, limit) = quota.inode_pool();
        if let Err(e) = charge(counter, 1, limit) {
            quota.nodes.fetch_sub(1, Ordering::Release);
            return Err(e);
        }
        let (uid, gid) = quota.owner.unwrap_or_else(|| if quota.sysfs || (quota.shared_memory && ino == 1) {
            (0, 0)
        } else {
            (scheduler::current_thread_uid(), scheduler::current_thread_gid())
        });
        Ok(Arc::new(Self {
            quota: quota.clone(),
            ino,
            kind,
            uid,
            gid,
            link: link.map(String::from),
            rdev: AtomicU32::new(0),
            links: AtomicU32::new(1),
            data: Mutex::new(Data {
                // Every mappable regular file owns its physical frames from
                // the first write. MAP_SHARED aliases never need a second
                // copy, and private mounts retain their own quota pool.
                storage: Storage::new(kind == FileType::Regular && quota.shared_pages),
                len: 0,
                mode,
                times: now(),
            }),
        }))
    }

    pub fn stat(&self) -> StatResult {
        let data = self.data.lock();
        StatResult {
            dos_attrs: 0,
            file_type: self.kind,
            size: self.link.as_ref().map_or(data.len, String::len) as u64,
            is_symlink: self.link.is_some(),
            uid: self.uid,
            gid: self.gid,
            mode: data.mode,
            times: data.times,
        }
    }

    pub fn identity(&self) -> (u64, u64) {
        (self.quota.dev as u64, self.ino as u64)
    }

    pub(crate) fn links(&self) -> u32 {
        self.links.load(Ordering::Acquire)
    }

    pub(crate) fn rdev(&self) -> u32 {
        self.rdev.load(Ordering::Acquire)
    }

    pub(crate) fn check(&self, needed: u16) -> Result<(), FsError> {
        if self.kind == FileType::Device {
            let dev = self.rdev();
            let mask = ((needed & 4) >> 2 | (needed & 2)) as u8;
            if dev == 0 || !self.quota.char_devices || needed & 1 != 0
                || !crate::syscall::linux::devices::allowed(false, dev >> 8, dev & 255, mask)
            {
                return Err(FsError::PermissionDenied);
            }
        }
        let uid = scheduler::current_thread_uid();
        let shift = if self.uid == uid {
            6
        } else if self.gid == scheduler::current_thread_gid()
            || scheduler::linux_group_member(self.gid as u32).unwrap_or(false) {
            3
        } else {
            0
        };
        let bits = posix::decode(self.data.lock().mode).unwrap_or(0);
        if (bits >> shift) & needed == needed || crate::fs::permissions::may_override(uid, crate::task::linux_identity::CAP_DAC_OVERRIDE) {
            Ok(())
        } else {
            Err(FsError::PermissionDenied)
        }
    }

    fn may_remove(&self, victim: &Node) -> Result<(), FsError> {
        let uid = scheduler::current_thread_uid();
        if victim.kind == FileType::Device && victim.rdev() == 0 { return Err(FsError::PermissionDenied); }
        if self.data.lock().mode & STICKY != 0 && uid != self.uid && uid != victim.uid
            && !crate::fs::permissions::may_override(uid, crate::task::linux_identity::CAP_FOWNER) {
            return Err(FsError::PermissionDenied);
        }
        Ok(())
    }

    pub fn chmod(&self, mode: u16) -> Result<(), FsError> {
        if self.quota.squashfs || self.quota.sysfs {
            return Err(FsError::ReadOnly);
        }
        let uid = scheduler::current_thread_uid();
        if uid != self.uid && !crate::fs::permissions::may_override(uid, crate::task::linux_identity::CAP_FOWNER) {
            return Err(FsError::PermissionDenied);
        }
        self.data.lock().mode = mode;
        Ok(())
    }

    pub fn set_times(
        &self,
        change: TimeUpdate,
        checked: (u16, u16, u16),
    ) -> Result<FileTimes, FsError> {
        if self.quota.squashfs || self.quota.sysfs {
            return Err(FsError::ReadOnly);
        }
        let mut data = self.data.lock();
        if checked != (self.uid, self.gid, data.mode) {
            return Err(FsError::PermissionDenied);
        }
        if let Some(t) = change.atime {
            data.times.atime = t;
        }
        if let Some((t, ns)) = change.mtime {
            data.times.mtime = t;
            data.times.mtime_nsec = ns;
        }
        Ok(data.times)
    }

    pub fn truncate(&self, len: u64) -> Result<(), FsError> {
        if self.kind == FileType::Device { return Err(FsError::InvalidPath); }
        if self.quota.squashfs || self.quota.sysfs {
            return Err(FsError::ReadOnly);
        }
        if self.kind == FileType::Directory {
            return Err(FsError::IsADirectory);
        }
        if self.link.is_some() {
            return Err(FsError::InvalidPath);
        }
        self.data.lock().resize(&self.quota, len)
    }

    /// A file of a disc image. Its content comes from another file, so no lock
    /// of this one may be held while it is read.
    fn disc(&self) -> Option<iso::File> {
        match &self.data.lock().storage {
            Storage::Disc(file) => Some(file.clone()),
            _ => None,
        }
    }

    pub fn read_all(&self) -> Result<Vec<u8>, FsError> {
        self.check(4)?;
        if self.kind == FileType::Directory {
            return Err(FsError::IsADirectory);
        }
        if self.link.is_some() {
            return Err(FsError::InvalidPath);
        }
        if let Some(file) = self.disc() {
            return file.read_all();
        }
        let data = self.data.lock();
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(data.len)
            .map_err(|_| FsError::NoSpace)?;
        bytes.resize(data.len, 0);
        data.read(0, &mut bytes)?;
        Ok(bytes)
    }
}

struct Entry {
    parent: u32,
    name: String,
    node: Arc<Node>,
}

struct Tree {
    entries: Vec<Entry>,
    next: u32,
}

impl Tree {
    fn find(&self, parent: u32, name: &str) -> Option<usize> {
        if self.entries[0].node.quota.squashfs {
            let found = self.entries.binary_search_by(|e| {
                e.parent.cmp(&parent).then_with(|| e.name.as_str().cmp(name))
            }).ok();
            if found.is_some() || !self.entries[0].node.quota.iso {
                return found;
            }
            // Discs take names in any case, like the volumes of anyOS.
            let first = self.entries.partition_point(|e| e.parent < parent);
            return self.entries[first..].iter()
                .take_while(|e| e.parent == parent)
                .position(|e| e.name.eq_ignore_ascii_case(name))
                .map(|at| first + at);
        }
        self.entries
            .iter()
            .position(|e| e.parent == parent && e.name == name)
    }

    fn walk(&self, path: &str) -> Result<Arc<Node>, FsError> {
        let mut index = 0;
        for component in path.split('/').filter(|s| !s.is_empty()) {
            let dir = &self.entries[index].node;
            if dir.kind != FileType::Directory {
                return Err(FsError::NotADirectory);
            }
            dir.check(1)?;
            index = self.find(dir.ino, component).ok_or(FsError::NotFound)?;
        }
        Ok(self.entries[index].node.clone())
    }

    fn parent<'a>(&self, path: &'a str) -> Result<(Arc<Node>, &'a str), FsError> {
        let (prefix, name) = path.rsplit_once('/').ok_or(FsError::InvalidPath)?;
        if name.is_empty() || name.len() > 255 || name == "." || name == ".." {
            return Err(FsError::InvalidPath);
        }
        let parent = self.walk(prefix)?;
        if parent.kind != FileType::Directory {
            return Err(FsError::NotADirectory);
        }
        parent.check(3)?;
        Ok((parent, name))
    }

    fn create(
        &mut self,
        path: &str,
        kind: FileType,
        mode: u16,
        link: Option<&str>,
    ) -> Result<Arc<Node>, FsError> {
        // A mount point resolves to the existing root of this volume.
        // There is no final component to split off in that case.
        if path == "/" {
            return Err(FsError::AlreadyExists);
        }
        let (parent, name) = self.parent(path)?;
        if self.find(parent.ino, name).is_some() {
            return Err(FsError::AlreadyExists);
        }
        let ino = self.next;
        self.next = ino.checked_add(1).ok_or(FsError::NoSpace)?;
        let node = Node::new(&parent.quota, ino, kind, mode, link)?;
        self.entries.try_reserve(1).map_err(|_| FsError::NoSpace)?;
        self.entries.push(Entry {
            parent: parent.ino,
            name: String::from(name),
            node: node.clone(),
        });
        parent.data.lock().modified();
        Ok(node)
    }

    fn remove(&mut self, index: usize) -> Result<(), FsError> {
        let ino = self.entries[index].node.ino;
        if self.entries.iter().any(|entry| entry.parent == ino) {
            return Err(FsError::DirectoryNotEmpty);
        }
        self.entries.swap_remove(index).node.links.fetch_sub(1, Ordering::Release);
        Ok(())
    }
}

#[derive(Clone)]
pub(crate) struct Volume {
    pub quota: Arc<Quota>,
    tree: Arc<Mutex<Tree>>,
    writers: Arc<AtomicUsize>,
    file_only: bool,
    pub readonly: bool,
    pub(crate) loop_lease: Option<Arc<crate::syscall::linux::loopdev::Lease>>,
}

impl Volume {
    pub fn new(mode: u16, bytes: usize, nodes: usize, noexec: bool) -> Result<Arc<Self>, FsError> {
        Self::private(mode, bytes, nodes, noexec, false, false, false)
    }

    /// Private, non-executable storage with pinned pages for shared data.
    pub(crate) fn private_data(mode: u16, bytes: usize, nodes: usize) -> Result<Arc<Self>, FsError> {
        Self::allocate(mode, bytes, nodes, true, Backing::PrivateData)
    }

    /// Storage in which everything belongs to one account.
    pub(crate) fn owned(mode: u16, bytes: usize, nodes: usize, (uid, gid): (u16, u16)) -> Result<Arc<Self>, FsError> {
        Self::allocate(mode, bytes, nodes, true, Backing::Owned(uid, gid))
    }

    pub(crate) fn private(mode: u16, bytes: usize, nodes: usize, noexec: bool, strict_atime: bool, devtmpfs: bool, char_devices: bool)
        -> Result<Arc<Self>, FsError>
    {
        Self::allocate(mode, bytes, nodes, noexec, Backing::Private { strict_atime, devtmpfs, char_devices })
    }

    pub(crate) fn devpts(opts: Instance) -> Result<Arc<Self>, FsError> {
        let volume = Self::allocate(encode_mode(0o755, true), PAGE, 2, true, Backing::Devpts(opts))?;
        volume.tree.lock().create("/ptmx", FileType::Device, encode_mode(opts.ptmxmode, false), None)?;
        Ok(volume)
    }

    /// Populate a fresh private /dev. The directory entries describe
    /// existing LXE endpoints. A raw tmpfs open of a device must fail,
    /// never read an empty file or bypass the LXE controller.
    pub(crate) fn populate_dev(volume: &mut Arc<Self>) -> Result<(), FsError> {
        let volume = Arc::get_mut(volume).ok_or(FsError::Busy)?;
        let mut tree = volume.tree.lock();
        for path in ["/shm", "/pts"] {
            tree.create(path, FileType::Directory, encode_mode(0o755, true), None)?;
        }
        for path in ["/null", "/zero", "/console", "/tty", "/urandom", "/ptmx", "/pts/ptmx"] {
            tree.create(path, FileType::Device, encode_mode(0o666, false), None)?;
        }
        for (alias, target) in [("/fd", "/proc/self/fd"), ("/stdin", "/proc/self/fd/0"),
            ("/stdout", "/proc/self/fd/1"), ("/stderr", "/proc/self/fd/2")] {
            tree.create(alias, FileType::Regular, encode_mode(0o777, false), Some(target))?;
        }
        Ok(())
    }

    /// A v1 hierarchy mounts controller filesystems on an actual tmpfs.
    /// No ordinary file may masquerade as an unsupported controller.
    pub(crate) fn cgroup_root() -> Result<Arc<Self>, FsError> {
        let controllers = ["/systemd", "/pids", "/devices", "/cpuacct", "/cpu"];
        let mode = encode_mode(0o755, true);
        let mut root = Self::new(mode, PAGE, controllers.len() + 1, true)?;
        for path in controllers {
            root.mkdir(path, Some(mode))?;
        }
        Arc::get_mut(&mut root).ok_or(FsError::Busy)?.readonly = true;
        Ok(root)
    }

    /// The shared-memory filesystem is owned by root even when the first
    /// process to access it is unprivileged. Its sticky bit protects peers.
    #[cfg(target_arch = "x86_64")]
    pub(crate) fn dev_shm() -> Result<Arc<Self>, FsError> {
        let pages = (crate::memory::physical::total_frames() / 8).min(SHM_MAX_PAGES);
        Self::allocate(encode_mode(0o1777, true), pages * PAGE, MAX_NODES, false, Backing::SharedMemory)
    }

    fn allocate(mode: u16, bytes: usize, nodes: usize, noexec: bool, backing: Backing)
        -> Result<Arc<Self>, FsError>
    {
        let shared_memory = matches!(backing, Backing::SharedMemory);
        let iso = matches!(backing, Backing::Iso);
        let squashfs = iso || matches!(backing, Backing::SquashFs);
        let noexec = noexec || squashfs;
        let (max, max_nodes) = match backing {
            Backing::PrivateData | Backing::Owned(..) | Backing::Private { .. } | Backing::Sysfs | Backing::Devpts(_) => (MAX_BYTES, MAX_NODES),
            Backing::SharedMemory => (SHM_MAX_PAGES * PAGE, MAX_NODES),
            Backing::SquashFs => (squashfs::MAX_VOLUME, squashfs::MAX_ENTRIES),
            Backing::Iso => (usize::MAX, iso::MOST_ENTRIES),
        };
        if !(1..=max).contains(&bytes) || !(1..=max_nodes).contains(&nodes) {
            return Err(FsError::InvalidPath);
        }
        let id = NEXT_DEVICE
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                (n < 0xff_ffff).then_some(n + 1)
            })
            .map_err(|_| FsError::NoSpace)?;
        let quota = Arc::new(Quota {
            dev: 0x4000 + id,
            max_pages: bytes.div_ceil(PAGE),
            max_nodes: nodes,
            noexec,
            shared_pages: !noexec || matches!(backing, Backing::PrivateData),
            strict_atime: matches!(backing, Backing::Private { strict_atime: true, .. }),
            char_devices: matches!(backing, Backing::Private { char_devices: true, .. }),
            devtmpfs: matches!(backing, Backing::Private { devtmpfs: true, .. }),
            shared_memory,
            owner: match backing {
                Backing::Owned(uid, gid) => Some((uid, gid)),
                _ => None,
            },
            squashfs,
            iso,
            sysfs: matches!(backing, Backing::Sysfs),
            devpts: match backing {
                Backing::Devpts(opts) => Some(Instance { dev: 0x4000 + id, ..opts }),
                _ => None,
            },
            open: AtomicUsize::new(0),
            pages: AtomicUsize::new(0),
            nodes: AtomicUsize::new(0),
        });
        let root = Node::new(&quota, 1, FileType::Directory, mode, None)?;
        Ok(Self::from_root(root))
    }

    /// A bind of a regular file exposes exactly one existing inode. Its
    /// pages, size, mode and quota stay shared after the source is unlinked.
    pub fn from_root(root: Arc<Node>) -> Arc<Self> {
        Arc::new(Self {
            quota: root.quota.clone(),
            writers: Arc::new(AtomicUsize::new(0)),
            file_only: root.kind == FileType::Regular,
            readonly: root.quota.squashfs || root.quota.sysfs || root.quota.devpts.is_some(),
            loop_lease: None,
            tree: Arc::new(Mutex::new(Tree {
                entries: alloc::vec![Entry {
                    parent: 0,
                    name: String::new(),
                    node: root
                }],
                next: 2,
            })),
        })
    }

    pub(super) fn writable_node(&self, path: &str) -> Result<Arc<Node>, FsError> {
        if self.readonly {
            return Err(FsError::ReadOnly);
        }
        self.node(path)
    }

    pub fn file_only(&self) -> bool {
        self.file_only
    }

    /// A bind of a directory sees the same tree and restrictions. Its
    /// writer count covers only descriptions opened via this new mount.
    pub fn bind_view(&self) -> Arc<Self> {
        Arc::new(Self {
            writers: Arc::new(AtomicUsize::new(0)),
            ..self.clone()
        })
    }

    pub fn has_writers(&self) -> bool {
        self.writers.load(Ordering::Acquire) != 0
    }

    pub fn node(&self, path: &str) -> Result<Arc<Node>, FsError> {
        self.tree.lock().walk(path)
    }

    pub(crate) fn mknod(&self, relative: &str, path: &str, mode: u16, dev: u32) -> Result<(), FsError> {
        if self.readonly { return Err(FsError::ReadOnly); }
        if !self.quota.char_devices { return Err(FsError::PermissionDenied); }
        self.writers.fetch_add(1, Ordering::AcqRel);
        let _writer = Writer(self.writers.clone());
        if !volume(path).is_some_and(|(v, rel)| core::ptr::eq(self, &*v) && rel == relative) {
            return Err(FsError::Busy);
        }
        let mut tree = self.tree.lock();
        let node = tree.create(relative, FileType::Device, encode_mode(mode, false), None)?;
        node.rdev.store(dev, Ordering::Release);
        Ok(())
    }

    pub(super) fn open(
        &self,
        relative: &str,
        path: &str,
        flags: FileFlags,
        mode: Option<u16>,
    ) -> Result<u32, FsError> {
        self.open_checked(relative, path, flags, mode, false)
    }

    /// Check O_CREAT | O_EXCL under the same tree lock as insertion.
    pub(crate) fn open_checked(
        &self,
        relative: &str,
        path: &str,
        flags: FileFlags,
        mode: Option<u16>,
        exclusive: bool,
    ) -> Result<u32, FsError> {
        if self.readonly && (flags.write || flags.truncate || flags.create) {
            return Err(FsError::ReadOnly);
        }
        let writer = if flags.write || flags.truncate || flags.create {
            self.writers.fetch_add(1, Ordering::AcqRel);
            Some(Writer(self.writers.clone()))
        } else {
            None
        };
        // A concurrent remount can replace this view between route
        // lookup and acquiring our writer count. Recheck before writing.
        if writer.is_some() && !volume(path).is_some_and(|(v, _)| core::ptr::eq(self, &*v)) {
            return Err(FsError::Busy);
        }
        let node = {
            let mut tree = self.tree.lock();
            match tree.walk(relative) {
                Ok(_) if flags.create && exclusive => return Err(FsError::AlreadyExists),
                Ok(n) => {
                    if n.link.is_some() {
                        return Err(FsError::InvalidPath);
                    }
                    if n.kind == FileType::Directory && (flags.write || flags.truncate) {
                        return Err(FsError::IsADirectory);
                    }
                    n.check(
                        (if flags.read { 4 } else { 0 })
                            | (if flags.write || flags.truncate { 2 } else { 0 }),
                    )?;
                    if n.kind == FileType::Device && n.rdev() >> 8 != 1 { return Err(FsError::PermissionDenied); }
                    if flags.truncate && n.kind != FileType::Device {
                        n.truncate(0)?;
                    }
                    n
                }
                Err(FsError::NotFound) if flags.create => tree.create(
                    relative,
                    FileType::Regular,
                    mode.unwrap_or_else(|| posix::encode(0o600, false)),
                    None,
                )?,
                Err(e) => return Err(e),
            }
        };
        let st = node.stat();
        let position = if flags.append { st.size } else { 0 };
        let many = crate::task::scheduler::current_fd_many();
        let mut vfs = vfs_lock();
        let state = vfs.as_mut().ok_or(FsError::IoError)?;
        if !state.has_slot(many) {
            return Err(FsError::TooManyOpenFiles);
        }
        let fd = state.alloc_slot().ok_or(FsError::TooManyOpenFiles)?;
        state.open_files[fd as usize] = Some(OpenFile {
            dos_attrs: 0,
            fd,
            path: String::from(path),
            file_type: st.file_type,
            flags,
            position,
            size: st.size,
            times: st.times,
            mode: st.mode,
            owner: None,
            mount_pin: None,
            path_retired: false,
            link: None,
            fs_id: 10,
            inode: node.ino,
            parent_cluster: 0,
            refcount: 1,
            advisory_lock: None,
            lock_cookie: 0,
            ofd_locks: Vec::new(),
            listing: None,
            tmpfs: Some(Arc::new(Handle {
                node: Pin::new(node, self.readonly),
                _writer: writer.filter(|_| flags.write),
                flags,
                position: Mutex::new(position),
            })),
            #[cfg(target_arch = "x86_64")]
            shm: None,
            seek_cache_offset: 0,
            seek_cache_cluster: 0,
            entry_dirty: false,
            touched: false,
            append_buffer_offset: 0,
            append_buffer: Vec::new(),
            readahead: ReadAheadState::new(position),
        });
        Ok(fd)
    }

    pub(super) fn mkdir(&self, path: &str, mode: Option<u16>) -> Result<(), FsError> {
        if self.readonly {
            return Err(if self.node(path).is_ok() {
                FsError::AlreadyExists
            } else {
                FsError::ReadOnly
            });
        }
        self.tree.lock().create(
            path,
            FileType::Directory,
            mode.unwrap_or_else(|| posix::encode(0o755, true)),
            None,
        )?;
        Ok(())
    }

    pub(super) fn symlink(&self, path: &str, target: &str) -> Result<(), FsError> {
        if self.readonly {
            return Err(FsError::ReadOnly);
        }
        if target.is_empty() || target.len() > 4096 {
            return Err(FsError::InvalidPath);
        }
        self.tree.lock().create(
            path,
            FileType::Regular,
            posix::encode(0o777, false),
            Some(target),
        )?;
        Ok(())
    }

    pub(super) fn readlink(&self, path: &str) -> Result<String, FsError> {
        self.node(path)?.link.clone().ok_or(FsError::InvalidPath)
    }

    pub(super) fn readdir(&self, path: &str) -> Result<Vec<DirEntry>, FsError> {
        let tree = self.tree.lock();
        let parent = tree.walk(path)?;
        if parent.kind != FileType::Directory {
            return Err(FsError::NotADirectory);
        }
        parent.check(4)?;
        if !self.readonly {
            parent.data.lock().accessed(self.quota.strict_atime);
        }
        let mut out = Vec::new();
        for entry in tree.entries.iter().filter(|e| e.parent == parent.ino) {
            let st = entry.node.stat();
            out.push(DirEntry {
                atime: st.times.atime,
                mtime_nsec: st.times.mtime_nsec,
                mtime: st.times.mtime,
                dos_attrs: 0,
                name: entry.name.clone(),
                file_type: st.file_type,
                size: st.size,
                is_symlink: st.is_symlink,
                uid: st.uid,
                gid: st.gid,
                mode: st.mode,
            });
        }
        if let Some(instance) = self.quota.devpts {
            for (number, uid, gid, mode) in instance.entries() {
                out.push(DirEntry {
                    atime: 0,
                    mtime_nsec: 0,
                    mtime: 0,
                    dos_attrs: 0,
                    name: alloc::format!("{}", number),
                    file_type: FileType::Device,
                    size: 0,
                    is_symlink: false,
                    uid,
                    gid,
                    mode: encode_mode(mode, false),
                });
            }
        }
        Ok(out)
    }

    pub(super) fn delete(&self, path: &str) -> Result<(), FsError> {
        if self.readonly {
            return Err(FsError::ReadOnly);
        }
        let mut tree = self.tree.lock();
        let (dir, name) = tree.parent(path)?;
        let index = tree.find(dir.ino, name).ok_or(FsError::NotFound)?;
        dir.may_remove(&tree.entries[index].node)?;
        tree.remove(index)?;
        dir.data.lock().modified();
        Ok(())
    }

    /// Publish an existing regular file under a second name atomically.
    /// POSIX sem_open relies on link rather than rename because a competing
    /// creator must receive EEXIST without replacing the existing object.
    pub(crate) fn link_file(&self, old: &str, new: &str) -> Result<(), FsError> {
        if self.readonly { return Err(FsError::ReadOnly); }
        self.writers.fetch_add(1, Ordering::AcqRel);
        let _writer = Writer(self.writers.clone());
        let local = |path| match volume(path) {
            Some((v, rel)) if core::ptr::eq(self, &*v) => Ok(rel),
            _ => Err(FsError::Busy),
        };
        let (old, new) = (local(old)?, local(new)?);
        if new == "/" { return Err(FsError::AlreadyExists); }
        let mut tree = self.tree.lock();
        let node = tree.walk(&old)?;
        if node.kind != FileType::Regular || node.link.is_some() {
            return Err(FsError::PermissionDenied);
        }
        let uid = scheduler::current_thread_uid();
        if node.uid != uid && !crate::fs::permissions::may_override(
            uid, crate::task::linux_identity::CAP_FOWNER,
        ) {
            return Err(FsError::PermissionDenied);
        }
        let (parent, name) = tree.parent(&new)?;
        if tree.find(parent.ino, name).is_some() { return Err(FsError::AlreadyExists); }
        // Aliases share the inode and page charges. Bound name storage too,
        // including on small mounts where the inode quota is already full.
        if tree.entries.len() >= self.quota.max_nodes.saturating_mul(2) {
            return Err(FsError::NoSpace);
        }
        tree.entries.try_reserve(1).map_err(|_| FsError::NoSpace)?;
        let name = String::from(name);
        node.links.fetch_add(1, Ordering::Release);
        tree.entries.push(Entry { parent: parent.ino, name, node });
        parent.data.lock().modified();
        Ok(())
    }

    pub(super) fn rename(&self, old: &str, new: &str) -> Result<(), FsError> {
        if self.readonly {
            return Err(FsError::ReadOnly);
        }
        let mut tree = self.tree.lock();
        let (from, old_name) = tree.parent(old)?;
        let (to, new_name) = tree.parent(new)?;
        let old_pos = tree.find(from.ino, old_name).ok_or(FsError::NotFound)?;
        from.may_remove(&tree.entries[old_pos].node)?;
        if old == new {
            return Ok(());
        }
        if new
            .strip_prefix(old)
            .is_some_and(|suffix| suffix.starts_with('/'))
        {
            return Err(FsError::InvalidPath);
        }
        if let Some(pos) = tree.find(to.ino, new_name) {
            if Arc::ptr_eq(&tree.entries[pos].node, &tree.entries[old_pos].node) {
                return Ok(());
            }
            if tree.entries[pos].node.kind != tree.entries[old_pos].node.kind {
                return Err(if tree.entries[pos].node.kind == FileType::Directory {
                    FsError::IsADirectory
                } else {
                    FsError::NotADirectory
                });
            }
            to.may_remove(&tree.entries[pos].node)?;
            tree.remove(pos)?;
        }
        let index = tree.find(from.ino, old_name).ok_or(FsError::NotFound)?;
        tree.entries[index].parent = to.ino;
        tree.entries[index].name = String::from(new_name);
        from.data.lock().modified();
        to.data.lock().modified();
        Ok(())
    }
}

/// Count open descriptions (including O_PATH) independently of names and
/// transient lookups. A duplicated description remains busy until final close.
pub(crate) struct Pin(Arc<Node>, bool);

impl Pin {
    fn new(node: Arc<Node>, readonly: bool) -> Self {
        node.quota.open.fetch_add(1, Ordering::AcqRel);
        Self(node, readonly)
    }

    pub fn for_path(path: &str) -> Option<Self> {
        let (volume, rel) = volume(path)?;
        Some(Self::new(volume.node(&rel).ok()?, volume.readonly))
    }

    pub fn readonly(&self) -> bool {
        self.1
    }
}

impl core::ops::Deref for Pin {
    type Target = Arc<Node>;
    fn deref(&self) -> &Arc<Node> {
        &self.0
    }
}

impl Drop for Pin {
    fn drop(&mut self) {
        self.0.quota.open.fetch_sub(1, Ordering::Release);
    }
}

/// Count descriptions, including dup/fork references until final close.
/// A separate writable name for the same inode does not block remounting.
struct Writer(Arc<AtomicUsize>);

impl Drop for Writer {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Release);
    }
}

pub(crate) struct Handle {
    pub node: Pin,
    _writer: Option<Writer>,
    flags: FileFlags,
    position: Mutex<u64>,
}

impl Handle {
    #[cfg(target_arch = "x86_64")]
    pub(crate) fn shared_pages(&self, offset: u64, len: u64, write: bool)
        -> Option<Result<(shm::Object, bool), FsError>>
    {
        let data = self.node.data.lock();
        let Storage::Shared(object) = &data.storage else { return None };
        let writable = self.flags.write && !self.node.readonly();
        if !self.flags.read || (write && !writable) {
            return Some(Err(FsError::PermissionDenied));
        }
        Some(object.pin(offset, len).map(|pinned| (pinned, writable)))
    }

    pub(super) fn read(&self, offset: Option<u64>, buf: &mut [u8]) -> Result<usize, FsError> {
        if !self.flags.read {
            return Err(FsError::BadFd);
        }
        if self.node.kind == FileType::Directory {
            return Err(FsError::IsADirectory);
        }
        match self.node.rdev() {
            0 => (),
            0x103 => return Ok(0),
            0x105 | 0x107 => { buf.fill(0); return Ok(buf.len()); }
            0x108 | 0x109 => { crate::random::fill_random(buf); return Ok(buf.len()); }
            _ => return Err(FsError::PermissionDenied),
        }
        if let Some(file) = self.node.disc() {
            let start = offset.unwrap_or_else(|| *self.position.lock());
            let n = file.read(start, buf)?;
            if offset.is_none() {
                *self.position.lock() = start + n as u64;
            }
            return Ok(n);
        }
        let mut pos = self.position.lock();
        let mut data = self.node.data.lock();
        let n = data.read(offset.unwrap_or(*pos), buf)?;
        if !self.node.readonly() && !buf.is_empty() {
            data.accessed(self.node.quota.strict_atime);
        }
        if offset.is_none() {
            *pos += n as u64;
        }
        Ok(n)
    }

    pub(super) fn write(&self, offset: Option<u64>, buf: &[u8]) -> Result<usize, FsError> {
        if !self.flags.write {
            return Err(FsError::BadFd);
        }
        if buf.is_empty() {
            return Ok(0);
        }
        let mut pos = self.position.lock();
        let mut data = self.node.data.lock();
        match self.node.rdev() {
            0 => (),
            0x107 => return Err(FsError::NoSpace),
            0x103 | 0x105 | 0x108 | 0x109 => return Ok(buf.len()),
            _ => return Err(FsError::PermissionDenied),
        }
        let start = if self.flags.append {
            data.len
        } else {
            offset.unwrap_or(*pos) as usize
        };
        let end = start.checked_add(buf.len()).ok_or(FsError::NoSpace)?;
        if end > data.len {
            data.resize(&self.node.quota, end as u64)?;
        }
        match &mut data.storage {
            Storage::Squash(..) | Storage::Disc(_) => return Err(FsError::ReadOnly),
            Storage::Bytes(pages) => {
                let mut done = 0;
                while done < buf.len() {
                    let index = start + done;
                    let len = (buf.len() - done).min(PAGE - index % PAGE);
                    pages[index / PAGE][index % PAGE..index % PAGE + len]
                        .copy_from_slice(&buf[done..done + len]);
                    done += len;
                }
            }
            #[cfg(target_arch = "x86_64")]
            Storage::Shared(object) => {
                // SAFETY: writes only read the source slice. The inode lock
                // pins the destination frames throughout the copy.
                unsafe { object.transfer(start as u64, buf.as_ptr().cast_mut(), buf.len(), true)?; }
            }
        }
        data.modified();
        if offset.is_none() {
            *pos = end as u64;
        }
        Ok(buf.len())
    }

    pub(super) fn seek(&self, delta: i64, whence: u32) -> Result<u64, FsError> {
        let mut pos = self.position.lock();
        let base = match whence {
            0 => 0,
            1 => *pos,
            2 => self.node.data.lock().len as u64,
            _ => return Err(FsError::InvalidPath),
        };
        *pos = base
            .checked_add_signed(delta)
            .filter(|n| *n <= i64::MAX as u64)
            .ok_or(FsError::InvalidPath)?;
        Ok(*pos)
    }

    pub(super) fn metadata(&self) -> (FileType, u64, u64, FileTimes, u16) {
        let pos = *self.position.lock();
        let st = self.node.stat();
        (st.file_type, st.size, pos, st.times, st.mode)
    }

    pub(super) fn truncate(&self, size: u64) -> Result<(), FsError> {
        if !self.flags.write {
            return Err(FsError::BadFd);
        }
        self.node.truncate(size)
    }
}

pub(crate) fn get(fd: u32) -> Option<Arc<Handle>> {
    if [&NODES, &squashfs::INODES, &iso::INODES].iter().all(|used| used.load(Ordering::Acquire) == 0) {
        return None;
    }
    let vfs = vfs_lock();
    vfs.as_ref()?
        .open_files
        .get(fd as usize)?
        .as_ref()?
        .tmpfs
        .clone()
}

/// Keep the virtual path intact during LXE's component and symlink walk.
/// Resolve to a backing path once, at VFS dispatch. After pivot_root the
/// covered rootfs is accessible only through a surviving disk mount.
pub(crate) enum Route {
    Native,
    Hidden,
    Socket(Arc<crate::syscall::linux::SocketNode>),
    Disk {
        backing: String,
        readonly: bool,
        pin: Arc<()>,
        /// Preserve a file bind during I/O even if it is concurrently detached.
        _file: Option<Arc<super::file_bind::Pin>>,
    },
    Ram(Arc<Volume>, String),
}

impl Route {
    pub(super) fn writable<'a>(&'a self, path: &'a str) -> Result<&'a str, FsError> {
        if matches!(self, Self::Disk { readonly: true, .. }) {
            return Err(FsError::ReadOnly);
        }
        self.backing(path)
    }

    pub(super) fn backing<'a>(&'a self, path: &'a str) -> Result<&'a str, FsError> {
        match self {
            Self::Native => Ok(path),
            Self::Disk { backing, .. } => Ok(backing),
            Self::Ram(..) | Self::Socket(_) | Self::Hidden => Err(FsError::NotFound),
        }
    }
}

pub(super) fn route(path: &str) -> Route {
    if crate::fs::exfat::links::hidden(path) {
        return Route::Hidden;
    }
    if crate::syscall::windows::hives::hidden(path) {
        return Route::Hidden;
    }
    if let Some(route) = crate::syscall::windows::registry::route(path) {
        return route;
    }
    if crate::task::linux_identity::MountNamespace::active() || path.contains("/dev/shm") || path.contains("/sys/") || path.ends_with("/sys")
        || crate::syscall::linux::in_home(path) {
        if let Some(route) = crate::syscall::linux::private_mount(path) {
            return match &route {
                Route::Disk { backing, .. } if crate::syscall::windows::hives::hidden(backing) => Route::Hidden,
                _ => route,
            };
        }
    }
    if path.contains('\0') {
        Route::Hidden
    } else {
        image(path).unwrap_or(Route::Native)
    }
}

/// The path is on an image that is mounted for all environments.
pub(super) fn image(path: &str) -> Option<Route> {
    squashfs::route(path).or_else(|| iso::route(path))
}

pub(crate) fn native_path(path: &str) -> bool {
    matches!(route(path), Route::Native)
}

pub(crate) fn volume(path: &str) -> Option<(Arc<Volume>, String)> {
    if let Route::Ram(volume, relative) = route(path) {
        Some((volume, relative))
    } else {
        None
    }
}

pub(super) fn disk_name(path: String, pin: Option<Arc<()>>) -> Result<String, FsError> {
    if pin.is_none() && !crate::task::linux_identity::MountNamespace::active() {
        return Ok(path);
    }
    crate::syscall::linux::private_disk_name(path, pin).ok_or(FsError::NotFound)
}

pub(crate) fn different_volumes(a: &str, b: &str) -> bool {
    match (volume(a), volume(b)) {
        (Some((a, _)), Some((b, _))) => !Arc::ptr_eq(&a, &b),
        (None, None) => false,
        _ => true,
    }
}

pub(crate) fn node(path: &str) -> Option<Arc<Node>> {
    let (volume, rel) = volume(path)?;
    volume.node(&rel).ok()
}
