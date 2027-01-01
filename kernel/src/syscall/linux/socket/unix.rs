//! Named UNIX stream endpoints. Queue ownership follows the bound open
//! file description, not its descriptor number. Half-closed peers use the
//! same bounded duplex transport as unnamed socketpairs.
use super::*;
use crate::task::scheduler;
use alloc::{borrow::Cow, collections::VecDeque, sync::Arc};
use core::sync::atomic::AtomicBool;

/// Peer credentials are fixed at listen/connect/socketpair time. Only
/// the receiving process decides how IDs map into its own namespace.
#[derive(Clone, Copy)]
pub(super) struct Peer {
    pub(super) pid: u32,
    pub(super) uid: u16,
    gid: u16,
}

impl Peer {
    pub(super) fn current() -> Option<Self> {
        let (pid, uid, gid) = scheduler::linux_socket_credentials(None)?;
        Some(Self { pid, uid, gid })
    }

    pub(super) fn copy_out(self, ptr: u64, lenp: u64, len: usize) -> u64 {
        let ns = scheduler::current_linux_identity();
        let mut bytes = [0u8; 12];
        bytes[..4].copy_from_slice(&scheduler::linux_pid_visible(self.pid).to_ne_bytes());
        bytes[4..8].copy_from_slice(&ns.shown(true, self.uid).to_ne_bytes());
        bytes[8..].copy_from_slice(&ns.shown(false, self.gid).to_ne_bytes());
        let count = len.min(bytes.len());
        if (count != 0 && !handlers::helpers::copy_to_user_bytes(ptr, &bytes[..count], 12))
            || !handlers::helpers::copy_to_user_bytes(lenp, &(count as u32).to_ne_bytes(), 4)
        {
            return linux_err(EFAULT);
        }
        0
    }
}

/// Abstract names begin with NUL. Filesystem names are absolute and
/// keyed by the backing volume, so a private tmpfs does not inherit
/// sockets on the directory that it covers.
enum Address<'a> {
    Name(Cow<'a, [u8]>, u32),
    Mounted(Arc<SocketNode>),
}

impl<'a> Address<'a> {
    fn filesystem(path: &'a str) -> Option<Self> {
        use crate::fs::vfs::tmpfs::Route;
        Some(match mounts::private_mount(path) {
            Some(Route::Hidden) => return None,
            Some(Route::Socket(socket)) => Self::Mounted(socket),
            Some(Route::Ram(ram, local)) => {
                Self::Name(Cow::Owned(local.into_bytes()), ram.quota.dev)
            }
            Some(Route::Disk { backing, .. }) => Self::Name(Cow::Owned(backing.into_bytes()), 0),
            _ => Self::Name(Cow::Borrowed(path.as_bytes()), 0),
        })
    }

    fn lookup(path: &'a str) -> Option<Self> {
        if !ACTIVE.load(Ordering::Acquire) && !crate::task::linux_identity::MountNamespace::active()
        {
            return None;
        }
        Self::filesystem(path)
    }

    fn matches(&self, b: &Binding) -> bool {
        match self {
            Self::Mounted(node) => Arc::ptr_eq(node, &b.node),
            Self::Name(path, dev) => {
                matches!(&b.address, Some(Address::Name(name, volume)) if name == path && volume == dev)
            }
        }
    }

    fn abstract_name(&self) -> bool {
        matches!(self, Self::Name(name, _) if name[0] == 0)
    }
}

/// A mount or O_PATH descriptor keeps the inode, never the listening
/// transport. Recreating the original name cannot redirect its users.
pub(crate) struct SocketNode {
    token: u32,
    mode: AtomicU32,
    ownership: Spinlock<(u32, u32)>,
    // Native endpoints are private to the launching task and its children.
    launcher: Option<u32>,
    /// They also have to belong to the user who made it, and so does every
    /// program between them and the launching task.
    same_user: bool,
}

struct Binding {
    packet: bool,
    /// Where messages for a datagram socket go, 0 for all others.
    queue: u32,
    node: Arc<SocketNode>,
    /// Linux sockaddr_un as bound by the caller, independent of the
    /// translated filesystem key and of any later mount alias.
    name: Arc<[u8]>,
    address: Option<Address<'static>>,
    listener: Option<Peer>,
    backlog: usize,
    pending: VecDeque<u32>,
    /// The socket is closed and only its name in the file system is left.
    ended: bool,
}

/// Names of closed sockets that programs leave behind. The oldest one goes
/// when there are more.
const MAX_ENDED: usize = 256;

impl Binding {
    fn stays(&self) -> bool {
        !self.ended || self.address.is_some()
    }
}

impl SocketNode {
    pub(in crate::syscall::linux) fn metadata(&self) -> (u32, u32, u32, u32) {
        let (owner, group) = *self.ownership.lock();
        (
            self.token,
            owner,
            group,
            self.mode.load(Ordering::Acquire),
        )
    }

    fn permits(&self, uid: u32, gid: u32, access: u32) -> bool {
        let (_, owner, group, mode) = self.metadata();
        if crate::task::scheduler::linux_capable(crate::task::linux_identity::CAP_DAC_OVERRIDE) {
            return access & 1 == 0 || mode & 0o111 != 0;
        }
        let shift = if owner == uid {
            6
        } else if group == gid || crate::task::scheduler::linux_group_member(group).unwrap_or(false) {
            3
        } else {
            0
        };
        (mode >> shift) & access == access
    }
}

static ACTIVE: AtomicBool = AtomicBool::new(false);
static BINDINGS: Spinlock<Vec<Binding>> = Spinlock::new(Vec::new());
static NEXT: AtomicU32 = AtomicU32::new(1);

fn address(p: u64, n: u64, bind: bool) -> Result<(Address<'static>, Vec<u8>), i32> {
    if !(3..=110).contains(&n) {
        return Err(EINVAL);
    }
    let mut bytes = handlers::helpers::copy_user_bytes(p, n as usize, 110).ok_or(EFAULT)?;
    if u16::from_ne_bytes([bytes[0], bytes[1]]) as u64 != AF_UNIX {
        return Err(EAFNOSUPPORT);
    }
    let name = &bytes[2..];
    if name[0] == 0 {
        // Abstract UNIX names belong to the network namespace. A
        // filesystem socket continues to be keyed by its backing volume.
        return Ok((Address::Name(Cow::Owned(name.to_vec()), netns::current_id()), bytes));
    }
    let path = core::str::from_utf8(name.split(|b| *b == 0).next().unwrap()).map_err(|_| EINVAL)?;
    if !bind {
        let visible = mounts::pseudo(path);
        if let Some(number) = visible.strip_prefix("/proc/self/fd/").filter(|n| !n.contains('/')) {
            let fd = number.parse::<u32>().map_err(|_| ENOENT)?;
            let entry = scheduler::current_fd_get(fd).ok_or(ENOENT)?;
            let FdKind::LinuxPath { id } = entry.kind else { return Err(ECONNREFUSED) };
            return Ok((Address::Mounted(opath::live_socket(id)?), bytes));
        }
    }
    let translated = linux_translate_absolute_path(&linux_lookup_path(path)?);
    let absolute = linux_resolve_translated_path(&translated, !bind, true)?;
    if bind && mounts::readonly(&absolute) {
        return Err(30);
    }
    if bind && (crate::fs::vfs::lstat(&absolute).is_ok() || fifo::metadata(&absolute).is_some()) {
        return Err(98);
    }
    if bind {
        crate::fs::vfs::foreign::create(&absolute).map_err(fs_errno)?;
    }
    let key = Address::filesystem(&absolute).ok_or(ENOENT)?;
    if bind {
        linux_resolve_cache_invalidate_path(&absolute);
        // Pathname sockets return one trailing NUL, even when bind()
        // supplied a full sun_path. Abstract addresses preserve every byte.
        bytes.truncate(2 + path.len());
        bytes.push(0);
    }
    match key {
        Address::Name(name, dev) => Ok((Address::Name(Cow::Owned(name.into_owned()), dev), bytes)),
        Address::Mounted(_) if bind => Err(98),
        Address::Mounted(node) => Ok((Address::Mounted(node), bytes)),
    }
}

pub(super) fn socket_name(state: LinuxSocketState, peer: bool, ptr: u64, lenp: u64) -> u64 {
    let name = match state {
        LinuxSocketState::UnixDatagram(own) if peer && own.tx == 0 => return linux_err(ENOTCONN),
        LinuxSocketState::UnixDatagram(own) => queue_name(if peer { own.tx } else { own.rx }),
        LinuxSocketState::UnixPair { rx, tx, .. } => {
            anon_pipe::destination(if peer { tx } else { rx })
        }
        _ if peer => return linux_err(ENOTCONN),
        LinuxSocketState::UnixBound { token } => {
            let bindings = BINDINGS.lock();
            let Some(bound) = bindings.iter().find(|b| b.node.token == token) else {
                return linux_err(EBADF);
            };
            Some(bound.name.clone())
        }
        LinuxSocketState::New => None,
        _ => return linux_err(EBADF),
    };
    let unnamed = (AF_UNIX as u16).to_ne_bytes();
    copy_sockaddr(ptr, lenp, name.as_deref().unwrap_or(&unnamed)).map_or_else(linux_err, |_| 0)
}

fn install(id: u32, state: LinuxSocketState) -> bool {
    let Some(i) = socket_index(id) else {
        return false;
    };
    let mut sockets = LINUX_SOCKETS.lock();
    let socket = &mut sockets[i];
    if !matches!(socket.kind, LinuxSocketKind::UnixStream | LinuxSocketKind::UnixSeqpacket)
        || !matches!(socket.state, LinuxSocketState::New)
    {
        return false;
    }
    socket.state = state;
    true
}

pub(super) fn bind(id: u32, ptr: u64, len: u64, launcher: Option<u32>, same_user: bool) -> u64 {
    if crate::task::confinement::current().is_some() { return linux_err(EACCES); }
    let (address, name) = match address(ptr, len, true) {
        Ok(value) => value,
        Err(e) => return linux_err(e),
    };
    let Some(socket) = socket_entry(id) else { return linux_err(EBADF) };
    let packet = socket.kind == LinuxSocketKind::UnixSeqpacket;
    let queue = if let LinuxSocketState::UnixDatagram(own) = socket.state { own.rx } else { 0 };
    let token = NEXT.fetch_add(1, Ordering::Relaxed);
    let owner = handlers::sys_getuid();
    let group = handlers::sys_getgid();
    let mode = if launcher.is_some() || address.abstract_name() {
        0o600
    } else {
        socket.mode as u32 & !(scheduler::current_linux_identity().umask() as u32)
    };
    let name = Arc::from(name);
    let mut bindings = BINDINGS.lock();
    if bindings.iter().any(|b| address.matches(b)) {
        return linux_err(98);
    }
    if bindings.try_reserve(1).is_err() {
        return linux_err(ENOMEM);
    }
    let installed = if queue != 0 { unix_dgram::set_name(id, token) } else { install(id, LinuxSocketState::UnixBound { token }) };
    if !installed {
        return linux_err(EINVAL);
    }
    bindings.push(Binding {
        packet,
        queue,
        name,
        node: Arc::new(SocketNode {
            token,
            ownership: Spinlock::new((owner, group)),
            mode: AtomicU32::new(mode),
            launcher,
            same_user,
        }),
        address: Some(address),
        listener: None,
        backlog: 0,
        pending: VecDeque::new(),
        ended: false,
    });
    ACTIVE.store(true, Ordering::Release);
    0
}

pub(super) fn listen(token: u32, backlog: u64) -> u64 {
    let Some(listener) = Peer::current() else {
        return linux_err(ESRCH);
    };
    let mut bindings = BINDINGS.lock();
    let Some(b) = bindings.iter_mut().find(|b| b.node.token == token) else {
        return linux_err(EBADF);
    };
    b.listener = Some(listener);
    b.backlog = backlog.clamp(1, 64) as usize;
    0
}

pub(super) fn ready(token: u32) -> bool {
    BINDINGS
        .lock()
        .iter()
        .any(|b| b.node.token == token && !b.pending.is_empty())
}

/// The name of a closed socket stays in its folder until a program removes it,
/// as on Linux. Abstract names and those of anyOS itself go at once.
pub(super) fn release(token: u32) {
    let (pending, removed) = {
        let mut bindings = BINDINGS.lock();
        let Some(i) = bindings.iter().position(|b| b.node.token == token) else {
            return;
        };
        let b = &mut bindings[i];
        let pending = core::mem::take(&mut b.pending);
        b.listener = None;
        b.ended = true;
        let mut gone = None;
        if b.node.launcher.is_some() || b.address.as_ref().is_none_or(Address::abstract_name) {
            gone = Some(i);
        } else if bindings.iter().filter(|b| b.ended).count() > MAX_ENDED {
            gone = (0..bindings.len()).filter(|&i| bindings[i].ended).min_by_key(|&i| bindings[i].node.token);
        }
        let removed = gone.map(|i| bindings.swap_remove(i));
        ACTIVE.store(!bindings.is_empty(), Ordering::Release);
        (pending, removed)
    };
    drop(removed);
    for peer in pending {
        socket_decref(peer);
    }
    crate::ipc::watch::notify(crate::ipc::watch::Source::Listener(token));
}

/// Take the name from the first socket that `matches`. One that is closed has
/// nothing else left.
fn take_name(bindings: &mut Vec<Binding>, matches: impl Fn(&Binding) -> bool) {
    let Some(i) = bindings.iter().position(matches) else { return };
    bindings[i].address = None;
    if !bindings[i].stays() {
        bindings.swap_remove(i);
        ACTIVE.store(!bindings.is_empty(), Ordering::Release);
    }
}

pub(in crate::syscall::linux) fn unlink(path: &str) -> Option<u64> {
    let key = Address::lookup(path)?;
    let uid = handlers::sys_getuid();
    let mut bindings = BINDINGS.lock();
    let b = bindings.iter().find(|b| key.matches(b))?;
    if uid != 0 && uid != b.node.ownership.lock().0 {
        return Some(linux_err(EACCES));
    }
    take_name(&mut bindings, |b| key.matches(b));
    drop(bindings);
    linux_resolve_cache_invalidate_path(path);
    Some(0)
}

/// Give a socket another name, as programs do to publish one that is ready.
/// The new name replaces a file or another socket. None: `old` is no socket.
pub(in crate::syscall::linux) fn rename(old: &str, new: &str, keep: bool) -> Option<u64> {
    use crate::fs::{file::FileType, vfs};
    let socket = node(old)?;
    let (_, owner, _, _) = socket.metadata();
    let uid = handlers::sys_getuid();
    if uid != 0 && uid != owner { return Some(linux_err(EACCES)); }
    if mounts::readonly(old) || mounts::readonly(new) { return Some(linux_err(30)); }
    let other = node(new);
    if other.as_ref().is_some_and(|other| Arc::ptr_eq(other, &socket)) { return Some(0); }
    let file = vfs::lstat(new);
    if keep && (other.is_some() || file.is_ok()) { return Some(linux_err(EEXIST)); }
    if let Err(e) = vfs::foreign::create(new) { return Some(linux_err(fs_errno(e))); }
    match file {
        Ok(st) if st.file_type == FileType::Directory => return Some(linux_err(21)), // EISDIR
        Ok(_) => {
            let result = linux_unlink_translated(new, false);
            if result != 0 { return Some(result); }
        }
        Err(_) => {}
    }
    let address = match Address::filesystem(new) {
        Some(Address::Name(name, dev)) => Address::Name(Cow::Owned(name.into_owned()), dev),
        _ => return Some(linux_err(EBUSY)),
    };
    let mut bindings = BINDINGS.lock();
    take_name(&mut bindings, |b| !Arc::ptr_eq(&b.node, &socket) && address.matches(b));
    match bindings.iter_mut().find(|b| Arc::ptr_eq(&b.node, &socket)) {
        Some(b) => b.address = Some(address),
        None => return Some(linux_err(ENOENT)),
    }
    drop(bindings);
    linux_resolve_cache_invalidate_path(old);
    linux_resolve_cache_invalidate_path(new);
    inotify::rename(old, new);
    Some(0)
}

/// A file has taken the place of a socket.
pub(in crate::syscall::linux) fn covered(path: &str) {
    if let Some(key) = Address::lookup(path) {
        take_name(&mut BINDINGS.lock(), |b| key.matches(b));
    }
}

/// The rest of a name below this folder, with its slash.
fn below<'a>(b: &'a Binding, folder: &[u8], volume: u32) -> Option<&'a [u8]> {
    match &b.address {
        Some(Address::Name(name, dev)) if *dev == volume => {
            name.strip_prefix(folder).filter(|rest| rest.first() == Some(&b'/'))
        }
        _ => None,
    }
}

/// A new folder is empty. Names of closed sockets from an earlier folder at
/// this place go, which native programs may have deleted.
pub(in crate::syscall::linux) fn new_folder(path: &str) {
    let Some(Address::Name(folder, volume)) = Address::lookup(path) else { return };
    let mut bindings = BINDINGS.lock();
    bindings.retain(|b| !b.ended || below(b, &folder, volume).is_none());
    ACTIVE.store(!bindings.is_empty(), Ordering::Release);
}

/// The sockets in a renamed folder go with it.
pub(in crate::syscall::linux) fn moved_folder(old: &str, new: &str) {
    let (Some(Address::Name(from, volume)), Some(Address::Name(to, target))) = (Address::lookup(old), Address::lookup(new))
    else { return };
    if volume != target {
        return;
    }
    let mut bindings = BINDINGS.lock();
    bindings.retain(|b| !b.ended || below(b, &to, volume).is_none());
    for b in bindings.iter_mut() {
        if let Some(rest) = below(b, &from, volume) {
            let name = [&*to, rest].concat();
            b.address = Some(Address::Name(Cow::Owned(name), volume));
        }
    }
    ACTIVE.store(!bindings.is_empty(), Ordering::Release);
}

/// Filesystem UNIX addresses have no backing disk inode. Update the shared
/// socket node so bind aliases and pinned descriptors observe one owner.
pub(in crate::syscall::linux) fn chown(path: &str, uid: u32, gid: u32) -> Option<u64> {
    let socket = node(path)?;
    if mounts::readonly(path) {
        return Some(linux_err(30));
    }
    let caller = handlers::sys_getuid();
    let group = handlers::sys_getgid();
    if !process::may_use_admin(&[uid], true) || !process::may_use_admin(&[gid], false) {
        return Some(linux_err(EPERM));
    }
    let mut ids = socket.ownership.lock();
    let owner = if uid == u32::MAX { ids.0 } else { uid };
    let target = if gid == u32::MAX { ids.1 } else { gid };
    if owner > u16::MAX as u32 || target > u16::MAX as u32 {
        return Some(linux_err(EINVAL));
    }
    if socket.launcher.is_some()
        || (caller != 0 && (caller != ids.0 || owner != caller || (target != ids.1 && target != group)))
    {
        return Some(linux_err(EPERM));
    }
    *ids = (owner, target);
    Some(0)
}

pub(in crate::syscall::linux) fn chmod(path: &str, mode: u32) -> Option<u64> {
    let socket = node(path)?;
    if mounts::readonly(path) {
        return Some(linux_err(30));
    }
    Some(socket.chmod(mode))
}

impl SocketNode {
    pub(in crate::syscall::linux) fn chmod(&self, mode: u32) -> u64 {
        let uid = handlers::sys_getuid();
        use crate::task::{linux_identity::{CAP_FOWNER, CAP_FSETID}, scheduler};
        let (owner, group) = *self.ownership.lock();
        if self.launcher.is_some() || (uid != owner && !scheduler::linux_capable(CAP_FOWNER)) {
            return linux_err(EPERM);
        }
        let keep_sgid = handlers::sys_getgid() == group
            || scheduler::linux_group_member(group).unwrap_or(false)
            || scheduler::linux_capable(CAP_FSETID);
        self.mode.store(mode & if keep_sgid { 0o2777 } else { 0o777 }, Ordering::Release);
        0
    }
}

pub(in crate::syscall::linux) fn access(path: &str, mode: u32) -> Option<u64> {
    let socket = node(path)?;
    let uid = handlers::sys_getuid();
    let gid = handlers::sys_getgid();
    Some(if socket.permits(uid, gid, mode) {
        0
    } else {
        linux_err(EACCES)
    })
}

pub(in crate::syscall::linux) fn node(path: &str) -> Option<Arc<SocketNode>> {
    let key = Address::lookup(path)?;
    if let Address::Mounted(socket) = key {
        return Some(socket);
    }
    BINDINGS
        .lock()
        .iter()
        .find(|b| key.matches(b))
        .map(|b| b.node.clone())
}

/// Names of the sockets directly in a directory, with their inodes. They
/// have no entry in the backing filesystem.
pub(in crate::syscall::linux) fn children(path: &str) -> Vec<(String, u32)> {
    let Some(Address::Name(parent, volume)) = Address::lookup(path) else { return Vec::new() };
    let Ok(parent) = core::str::from_utf8(&parent) else { return Vec::new() };
    let parent = parent.trim_end_matches('/');
    let mut names: Vec<(String, u32)> = BINDINGS.lock().iter().filter_map(|b| {
        let Some(Address::Name(name, dev)) = &b.address else { return None };
        if *dev != volume { return None; }
        let name = core::str::from_utf8(name).ok()?.strip_prefix(parent)?.strip_prefix('/')?;
        if name.is_empty() || name.contains('/') { return None; }
        Some((String::from(name), b.node.token))
    }).collect();
    // Bindings move when another one ends. A listing in several parts
    // counts entries, so their order has to stay.
    names.sort_unstable_by_key(|n| n.1);
    names
}

pub(in crate::syscall::linux) fn metadata(path: &str) -> Option<(u32, u32, u32, u32)> {
    node(path).map(|socket| socket.metadata())
}

/// The address is a file that is no socket, or one whose program has ended.
fn names_file(ptr: u64, len: u64) -> bool {
    let Some(bytes) = handlers::helpers::copy_user_bytes(ptr, len as usize, 110) else { return false };
    let Some(name) = bytes.get(2..).and_then(|name| name.split(|b| *b == 0).next()) else { return false };
    let Ok(path) = core::str::from_utf8(name) else { return false };
    linux_lookup_path(path)
        .and_then(|path| linux_resolve_translated_path(&linux_translate_absolute_path(&path), true, false))
        .is_ok_and(|path| crate::fs::vfs::stat(&path).is_ok())
}

/// Why there is no socket at an address.
fn nobody(address: &Address, ptr: u64, len: u64) -> i32 {
    if address.abstract_name() || matches!(address, Address::Mounted(_)) || names_file(ptr, len) {
        ECONNREFUSED
    } else {
        ENOENT
    }
}

/// The queue of the datagram socket at an address that the caller may write to.
pub(super) fn datagram_queue(ptr: u64, len: u64) -> Result<u32, i32> {
    if crate::task::confinement::current().is_some() { return Err(EACCES); }
    let (address, _) = address(ptr, len, false)?;
    let (uid, gid) = (handlers::sys_getuid(), handlers::sys_getgid());
    let bindings = BINDINGS.lock();
    let Some(b) = bindings.iter().find(|b| address.matches(b)) else {
        drop(bindings);
        return Err(nobody(&address, ptr, len));
    };
    if !b.node.permits(uid, gid, 2) {
        return Err(EACCES);
    }
    if b.ended {
        return Err(ECONNREFUSED); // The number may already belong to another queue.
    }
    match b.queue {
        0 => Err(91), // EPROTOTYPE
        queue => Ok(queue),
    }
}

pub(super) fn queue_name(queue: u32) -> Option<Arc<[u8]>> {
    BINDINGS.lock().iter().find(|b| b.queue == queue && !b.ended).map(|b| b.name.clone())
}

pub(super) fn connect(id: u32, ptr: u64, len: u64) -> u64 {
    if crate::task::confinement::current().is_some() { return linux_err(EACCES); }
    let (address, _) = match address(ptr, len, false) {
        Ok(value) => value,
        Err(e) => return linux_err(e),
    };
    let uid = handlers::sys_getuid();
    let gid = handlers::sys_getgid();
    let Some(socket) = socket_entry(id) else { return linux_err(EBADF) };
    let packet = socket.kind == LinuxSocketKind::UnixSeqpacket;
    let (token, launcher, listener, name, only_user) = {
        let bindings = BINDINGS.lock();
        let Some(b) = bindings.iter().find(|b| address.matches(b)) else {
            drop(bindings);
            return linux_err(nobody(&address, ptr, len));
        };
        if b.node.launcher.is_none() && !b.node.permits(uid, gid, 2) {
            return linux_err(EACCES);
        }
        if b.packet != packet || b.queue != 0 {
            return linux_err(if address.abstract_name() { ECONNREFUSED } else { 91 }); // EPROTOTYPE
        }
        let Some(listener) = b.listener else {
            return linux_err(ECONNREFUSED);
        };
        if b.pending.len() >= b.backlog {
            return linux_err(EAGAIN);
        }
        let only_user = b.node.same_user.then(|| b.node.ownership.lock().0);
        (b.node.token, b.node.launcher, listener, b.name.clone(), only_user)
    };
    if let Some(root) = launcher {
        // The Linux user launcher drops its UID before exec. Check its
        // ancestry instead of opening the socket to unrelated LXE tasks.
        // Never acquire scheduler locks under BINDINGS.
        let mut parent = scheduler::current_parent_tid();
        for _ in 0..32 {
            if parent == root || parent == 0 {
                break;
            }
            parent = scheduler::get_thread_parent_tid(parent);
        }
        if parent != root {
            return linux_err(EACCES);
        }
        if only_user.is_some_and(|owner| {
            use crate::task::linux_identity::{started_by, works_for};
            !works_for(uid, owner) || !started_by(owner, root, scheduler::current_parent_tid(), scheduler::origin)
        }) {
            return linux_err(EACCES);
        }
    }
    let Some(client) = Peer::current() else {
        return linux_err(ESRCH);
    };
    let Some(peer) = socket_alloc(socket.kind, 0) else {
        return linux_err(ENOMEM);
    };
    let rx = anon_pipe::create_socket(packet);
    let tx = anon_pipe::create_addressed_socket(name, packet);
    if rx == 0 || tx == 0 {
        for p in [rx, tx] {
            if p != 0 {
                anon_pipe::decref_read(p);
                anon_pipe::decref_write(p);
            }
        }
        socket_decref(peer);
        return linux_err(ENOMEM);
    }
    let local_state = LinuxSocketState::UnixPair {
        peer: listener,
        rx,
        tx,
        packet,
    };
    socket_set_state(
        peer,
        LinuxSocketState::UnixPair {
            peer: client,
            rx: tx,
            tx: rx,
            packet,
        },
    );
    let outcome = {
        let mut bindings = BINDINGS.lock();
        match bindings
            .iter_mut()
            .find(|b| b.node.token == token && address.matches(b))
        {
            Some(b) if b.pending.len() >= b.backlog => EAGAIN,
            Some(b) => {
                if b.pending.try_reserve(1).is_err() {
                    ENOMEM
                } else if !install(id, local_state) {
                    EISCONN
                } else {
                    b.pending.push_back(peer);
                    0
                }
            }
            None => ECONNREFUSED,
        }
    };
    if outcome != 0 {
        close_socket_state(local_state);
        socket_decref(peer);
        return linux_err(outcome);
    }
    crate::ipc::watch::notify(crate::ipc::watch::Source::Listener(token));
    0
}

pub(super) fn accept(fd: u32, token: u32, ptr: u64, lenp: u64, flags: u64) -> u64 {
    let mut waiter = crate::ipc::watch::Waiter::default();
    let registered = !fd_nonblock(fd) && waiter.add(crate::ipc::watch::Source::Listener(token));
    let socket_id = loop {
        {
            let mut bindings = BINDINGS.lock();
            let Some(b) = bindings.iter_mut().find(|b| b.node.token == token) else {
                return linux_err(EBADF);
            };
            if b.backlog == 0 {
                return linux_err(EINVAL);
            }
            if let Some(peer) = b.pending.pop_front() {
                break peer;
            }
        }
        if fd_nonblock(fd) {
            return linux_err(EAGAIN);
        }
        if scheduler::current_has_pending_signal() {
            return linux_err(ERESTARTSYS);
        }
        data_wait::sleep_for(&waiter, registered, None);
    };
    publish_accepted(socket_id, flags, ptr, lenp, &(AF_UNIX as u16).to_ne_bytes())
}
