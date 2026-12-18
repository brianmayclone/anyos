//! Named UNIX stream endpoints. Queue ownership follows the bound open
//! file description, not its descriptor number. Half-closed peers use the
//! same bounded duplex transport as unnamed socketpairs.
use super::*;
use crate::task::scheduler;
use alloc::{borrow::Cow, collections::VecDeque};
use core::sync::atomic::AtomicBool;

/// Peer credentials are fixed at listen/connect/socketpair time. Only
/// the receiving process decides how IDs map into its own namespace.
#[derive(Clone, Copy)]
pub(super) struct Peer {
    pid: u32,
    uid: u16,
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
        bytes[4..8].copy_from_slice(&(ns.display(true, self.uid) as u32).to_ne_bytes());
        bytes[8..].copy_from_slice(&(ns.display(false, self.gid) as u32).to_ne_bytes());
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
#[derive(PartialEq, Eq)]
struct Address<'a> {
    path: Cow<'a, [u8]>,
    device: u32,
}

impl<'a> Address<'a> {
    fn filesystem(path: &'a str) -> Option<Self> {
        use crate::fs::vfs::tmpfs::Route;
        let (path, device) = match mounts::private_mount(path) {
            Some(Route::Hidden) => return None,
            Some(Route::Ram(ram, local)) => (Cow::Owned(local.into_bytes()), ram.quota.dev),
            Some(Route::Disk { backing, .. }) => (Cow::Owned(backing.into_bytes()), 0),
            _ => (Cow::Borrowed(path.as_bytes()), 0),
        };
        Some(Self { path, device })
    }

    fn lookup(path: &'a str) -> Option<Self> {
        if !ACTIVE.load(Ordering::Acquire) {
            return None;
        }
        Self::filesystem(path)
    }
}

struct Binding {
    token: u32,
    address: Option<Address<'static>>,
    mode: u32,
    owner: u32,
    // Native endpoints are private to the launching task and its children.
    launcher: Option<u32>,
    group: u32,
    listener: Option<Peer>,
    backlog: usize,
    pending: VecDeque<u32>,
}

impl Binding {
    fn permits(&self, uid: u32, gid: u32, access: u32) -> bool {
        if uid == 0 {
            return access & 1 == 0 || self.mode & 0o111 != 0;
        }
        let shift = if self.owner == uid {
            6
        } else if self.group == gid {
            3
        } else {
            0
        };
        (self.mode >> shift) & access == access
    }
}

static ACTIVE: AtomicBool = AtomicBool::new(false);
static BINDINGS: Spinlock<Vec<Binding>> = Spinlock::new(Vec::new());
static NEXT: AtomicU32 = AtomicU32::new(1);

fn address(p: u64, n: u64, bind: bool) -> Result<Address<'static>, i32> {
    if !(3..=110).contains(&n) {
        return Err(EINVAL);
    }
    let bytes = handlers::helpers::copy_user_bytes(p, n as usize, 110).ok_or(EFAULT)?;
    if u16::from_ne_bytes([bytes[0], bytes[1]]) as u64 != AF_UNIX {
        return Err(EAFNOSUPPORT);
    }
    let name = &bytes[2..];
    if name[0] == 0 {
        return Ok(Address {
            path: Cow::Owned(name.to_vec()),
            device: 0,
        });
    }
    let path = core::str::from_utf8(name.split(|b| *b == 0).next().unwrap()).map_err(|_| EINVAL)?;
    let translated = linux_translate_path(path);
    let absolute = linux_resolve_translated_path(&translated, !bind, true)?;
    if bind && mounts::readonly(&absolute) {
        return Err(30);
    }
    if bind && (crate::fs::vfs::lstat(&absolute).is_ok() || fifo::metadata(&absolute).is_some()) {
        return Err(98);
    }
    let key = Address::filesystem(&absolute).ok_or(ENOENT)?;
    if bind {
        linux_resolve_cache_invalidate_path(&absolute);
    }
    Ok(Address {
        path: Cow::Owned(key.path.into_owned()),
        device: key.device,
    })
}

fn install(id: u32, state: LinuxSocketState) -> bool {
    let Some(i) = socket_index(id) else {
        return false;
    };
    let mut sockets = LINUX_SOCKETS.lock();
    let socket = &mut sockets[i];
    if socket.kind != LinuxSocketKind::UnixStream || !matches!(socket.state, LinuxSocketState::New)
    {
        return false;
    }
    socket.state = state;
    true
}

pub(super) fn bind(id: u32, ptr: u64, len: u64, launcher: Option<u32>) -> u64 {
    let address = match address(ptr, len, true) {
        Ok(value) => value,
        Err(e) => return linux_err(e),
    };
    let token = NEXT.fetch_add(1, Ordering::Relaxed);
    let owner = handlers::sys_getuid();
    let group = handlers::sys_getgid();
    let mode = if launcher.is_some() || address.path[0] == 0 {
        0o600
    } else {
        0o777 & !(scheduler::current_linux_identity().umask() as u32)
    };
    let mut bindings = BINDINGS.lock();
    if bindings
        .iter()
        .any(|b| b.address.as_ref() == Some(&address))
    {
        return linux_err(98);
    }
    if bindings.try_reserve(1).is_err() {
        return linux_err(ENOMEM);
    }
    if !install(id, LinuxSocketState::UnixBound { token }) {
        return linux_err(EINVAL);
    }
    bindings.push(Binding {
        token,
        address: Some(address),
        owner,
        mode,
        launcher,
        group,
        listener: None,
        backlog: 0,
        pending: VecDeque::new(),
    });
    ACTIVE.store(true, Ordering::Release);
    0
}

pub(super) fn listen(token: u32, backlog: u64) -> u64 {
    let Some(listener) = Peer::current() else {
        return linux_err(ESRCH);
    };
    let mut bindings = BINDINGS.lock();
    let Some(b) = bindings.iter_mut().find(|b| b.token == token) else {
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
        .any(|b| b.token == token && !b.pending.is_empty())
}

pub(super) fn release(token: u32) {
    let binding = {
        let mut bindings = BINDINGS.lock();
        let Some(i) = bindings.iter().position(|b| b.token == token) else {
            return;
        };
        let removed = bindings.swap_remove(i);
        ACTIVE.store(!bindings.is_empty(), Ordering::Release);
        removed
    };
    for peer in binding.pending {
        socket_decref(peer);
    }
}

pub(in crate::syscall::linux) fn unlink(path: &str) -> Option<u64> {
    let key = Address::lookup(path)?;
    let uid = handlers::sys_getuid();
    let mut bindings = BINDINGS.lock();
    let b = bindings
        .iter_mut()
        .find(|b| b.address.as_ref() == Some(&key))?;
    if uid != 0 && uid != b.owner {
        return Some(linux_err(EACCES));
    }
    b.address = None;
    drop(bindings);
    linux_resolve_cache_invalidate_path(path);
    Some(0)
}

pub(in crate::syscall::linux) fn chmod(path: &str, mode: u32) -> Option<u64> {
    let key = Address::lookup(path)?;
    let uid = handlers::sys_getuid();
    let readonly = mounts::readonly(path);
    let mut bindings = BINDINGS.lock();
    let socket = bindings
        .iter_mut()
        .find(|b| b.address.as_ref() == Some(&key))?;
    if readonly {
        return Some(linux_err(30));
    }
    if socket.launcher.is_some() || (uid != 0 && uid != socket.owner) {
        return Some(linux_err(EPERM));
    }
    socket.mode = mode & 0o777;
    Some(0)
}

pub(in crate::syscall::linux) fn access(path: &str, mode: u32) -> Option<u64> {
    let key = Address::lookup(path)?;
    let uid = handlers::sys_getuid();
    let gid = handlers::sys_getgid();
    let bindings = BINDINGS.lock();
    let socket = bindings.iter().find(|b| b.address.as_ref() == Some(&key))?;
    Some(if socket.permits(uid, gid, mode) {
        0
    } else {
        linux_err(EACCES)
    })
}

pub(in crate::syscall::linux) fn metadata(path: &str) -> Option<(u32, u32, u32, u32)> {
    let key = Address::lookup(path)?;
    BINDINGS
        .lock()
        .iter()
        .find(|b| b.address.as_ref() == Some(&key))
        .map(|b| (b.token, b.owner, b.group, b.mode))
}

pub(super) fn connect(id: u32, ptr: u64, len: u64) -> u64 {
    let address = match address(ptr, len, false) {
        Ok(value) => value,
        Err(e) => return linux_err(e),
    };
    let uid = handlers::sys_getuid();
    let gid = handlers::sys_getgid();
    let (token, launcher, listener) = {
        let bindings = BINDINGS.lock();
        let Some(b) = bindings
            .iter()
            .find(|b| b.address.as_ref() == Some(&address))
        else {
            return linux_err(if address.path[0] == 0 {
                ECONNREFUSED
            } else {
                ENOENT
            });
        };
        if b.launcher.is_none() && !b.permits(uid, gid, 2) {
            return linux_err(EACCES);
        }
        let Some(listener) = b.listener else {
            return linux_err(ECONNREFUSED);
        };
        if b.pending.len() >= b.backlog {
            return linux_err(EAGAIN);
        }
        (b.token, b.launcher, listener)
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
    }
    let Some(client) = Peer::current() else {
        return linux_err(ESRCH);
    };
    let Some(peer) = socket_alloc(LinuxSocketKind::UnixStream, 0) else {
        return linux_err(ENOMEM);
    };
    let rx = if launcher.is_some() {
        anon_pipe::create_service_stream()
    } else {
        anon_pipe::create_socket(false)
    };
    let tx = anon_pipe::create_socket(false);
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
        packet: false,
    };
    socket_set_state(
        peer,
        LinuxSocketState::UnixPair {
            peer: client,
            rx: tx,
            tx: rx,
            packet: false,
        },
    );
    let outcome = {
        let mut bindings = BINDINGS.lock();
        match bindings
            .iter_mut()
            .find(|b| b.token == token && b.address.as_ref() == Some(&address))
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
    0
}

pub(super) fn accept(fd: u32, token: u32, ptr: u64, lenp: u64, flags: u64) -> u64 {
    let socket_id = loop {
        {
            let mut bindings = BINDINGS.lock();
            let Some(b) = bindings.iter_mut().find(|b| b.token == token) else {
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
            return linux_err(EINTR);
        }
        handlers::sys_sleep(2);
    };
    publish_accepted(socket_id, flags, ptr, lenp, &(AF_UNIX as u16).to_ne_bytes())
}
