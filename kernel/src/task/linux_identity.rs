//! LXE-local credential scope. The native UID, GID and capabilities remain
//! authoritative outside this scope. A scope maps the caller's own ID only, but
//! can show it under another number, such as 0 while a sandbox is set up. Checks
//! always use the native ID: a number inside a scope never grants anything.
use alloc::{sync::{Arc, Weak}, vec::Vec};
use crate::sync::spinlock::Spinlock;
use core::sync::atomic::{AtomicBool, AtomicI16, AtomicU16, AtomicU32, Ordering};

const MAPPED_UID: u32 = 1;
const MAPPED_GID: u32 = 2;
const DENY_GROUPS: u32 = 4;
/// UID/GID presented for unmapped namespace credentials, also exposed in
/// procfs so applications can distinguish them from mapped identities.
pub(crate) const OVERFLOW: u16 = 65534;
/// Programs of root with `--user` run as this one.
pub(crate) use super::users::linux_admin::UID as DESKTOP_USER;

/// Whether a program of user `listener` that listens only for its own user
/// takes a connection of user `opener`. Native programs of root reach the Linux
/// programs of root. The other way round these would get at the rights of root
/// that they have given away.
pub(crate) fn takes_connection(listener: u16, opener: u16) -> bool {
    listener == opener || (opener == 0 && listener == DESKTOP_USER)
}

/// Whether a Linux program of user `program` may have been started by `user`.
/// The numbers alone do not tell the programs of root from an account with the
/// number 1000, `started_by` does.
pub(crate) fn works_for(program: u32, user: u32) -> bool {
    program == user || (user == 0 && program == DESKTOP_USER as u32)
}

/// Whether the program below `parent` descends from `root` without a change of
/// the account. `origin` has the parent of a thread, its user, and whether it is
/// a Linux program: those of root give away its rights and have another number.
pub(crate) fn started_by(user: u32, root: u32, mut parent: u32, origin: impl Fn(u32) -> Option<(u32, u16, bool)>) -> bool {
    for _ in 0..32 {
        let Some((next, uid, linux)) = origin(parent) else { return false };
        if uid as u32 != user && !(linux && works_for(uid as u32, user)) {
            return false;
        }
        if parent == root {
            return true;
        }
        parent = next;
    }
    false
}
pub const CAP_CHOWN: u64 = 1;
pub const CAP_DAC_OVERRIDE: u64 = 1 << 1;
pub const CAP_FOWNER: u64 = 1 << 3;
pub const CAP_FSETID: u64 = 1 << 4;
pub const CAP_KILL: u64 = 1 << 5;
pub const CAP_NET_BIND_SERVICE: u64 = 1 << 10;
pub const CAP_NET_RAW: u64 = 1 << 13;
pub const CAP_AUDIT_WRITE: u64 = 1 << 29;
pub const CAP_SETGID: u64 = 1 << 6;
pub const CAP_SETUID: u64 = 1 << 7;
// Only applies to creation of nested namespaces, never to native privileges.
pub const CAP_SYS_ADMIN: u64 = 1 << 21;
pub const CAP_SYS_CHROOT: u64 = 1 << 18;
pub const CAP_SYS_RESOURCE: u64 = 1 << 24;
pub const CAP_NET_ADMIN: u64 = 1 << 12;
pub const CAP_SETPCAP: u64 = 1 << 8;
pub const CAP_MKNOD: u64 = 1 << 27;
pub const CAP_SETFCAP: u64 = 1 << 31;
// Privilege checks do not imply that every underlying operation is
// available. In particular unsupported raw protocols still fail closed.
const ROOT_CAPS: u64 = CAP_CHOWN | CAP_DAC_OVERRIDE | CAP_FOWNER | CAP_FSETID
    | CAP_KILL | CAP_SETGID | CAP_SETUID | CAP_SETPCAP | CAP_NET_BIND_SERVICE
    | CAP_NET_ADMIN | CAP_NET_RAW | CAP_SYS_CHROOT | CAP_SYS_ADMIN | CAP_SYS_RESOURCE
    | CAP_MKNOD | CAP_AUDIT_WRITE | CAP_SETFCAP;
const LOCAL_CAPS: u64 = CAP_SETGID | CAP_SETUID | CAP_SYS_ADMIN | CAP_SYS_CHROOT;
const SUPPORTED_CAPS: u64 = ROOT_CAPS | LOCAL_CAPS;
pub const CAP_LAST: u32 = 63 - SUPPORTED_CAPS.leading_zeros();

// The empty read-only root is shared only by CLONE_FS siblings. A global
// count keeps the hot path free of scheduler locks in ordinary LXE boots.
static SEALED: AtomicU32 = AtomicU32::new(0);

#[derive(Debug)]
pub struct FsRoot(AtomicBool);

impl FsRoot {
    fn new(sealed: bool) -> Arc<Self> {
        if sealed {
            SEALED.fetch_add(1, Ordering::AcqRel);
        }
        Arc::new(Self(AtomicBool::new(sealed)))
    }

    pub fn seal(&self) {
        SEALED.fetch_add(1, Ordering::AcqRel);
        if self.0.swap(true, Ordering::AcqRel) {
            SEALED.fetch_sub(1, Ordering::AcqRel);
        }
    }

    pub fn any_sealed() -> bool {
        SEALED.load(Ordering::Acquire) != 0
    }
}

impl Drop for FsRoot {
    fn drop(&mut self) {
        if self.0.load(Ordering::Relaxed) {
            SEALED.fetch_sub(1, Ordering::AcqRel);
        }
    }
}
static NEXT_ID: AtomicU32 = AtomicU32::new(1);

/// Objects retained across unlink and reuse for namespace-local mounts.
#[derive(Clone)]
pub(crate) enum BindEntry {
    Mqueue { owner: Arc<crate::syscall::linux::objects::Ipc> },
    Cgroup {
        group: Arc<super::device_groups::Group>,
        controller: super::device_groups::Controller,
        covered: Arc<crate::fs::vfs::tmpfs::Node>,
    },
    Proc {
        owner: Arc<PidNamespace>,
        _pin: Arc<crate::fs::vfs::file_bind::Pin>,
    },
    Network {
        handle: Arc<crate::syscall::linux::netns::Binding>,
        _pin: Arc<crate::fs::vfs::file_bind::Pin>,
    },
    Socket(Arc<crate::syscall::linux::SocketNode>),
    File(Arc<crate::fs::vfs::file_bind::Pin>),
    PinnedFile {
        source: Arc<crate::fs::vfs::file_bind::Pin>,
        _covered: Arc<crate::fs::vfs::file_bind::Pin>,
    },
    /// A directory attached before pivot_root, such as a container volume.
    PinnedDirectory { _source: Arc<crate::fs::vfs::file_bind::Pin>, _covered: Arc<crate::fs::vfs::file_bind::Pin> },
    /// Keep a disk directory hidden by tmpfs from being renamed or
    /// replaced through another alias before the final detach.
    CoveredDirectory { _pin: Arc<crate::fs::vfs::file_bind::Pin> },
}

/// Private LXE bindings. Both paths are relative to the Linux
/// root, never native VFS mount points. Normal fork shares the table.
#[derive(Clone)]
pub(crate) struct DirectoryBind {
    /// Stable across pivots and namespace copies, distinct for every bind.
    pub pin: Arc<()>,
    /// Stable identifier for descriptors whose mount moves with pivot_root.
    pub mount_id: u32,
    /// Nonzero for shared mounts, stable when a namespace is copied.
    pub shared: u32,
    /// A slave receives mount events from this group without sending any back.
    pub master: u32,
    pub source: Arc<str>,
    pub target: Arc<str>,
    pub flags: u64,
    pub ram: Option<Arc<crate::fs::vfs::tmpfs::Volume>>,
    pub entry: Option<BindEntry>,
    pub hides: Hidden,
}

/// Mounts below the target of another mount that came later.
#[derive(Clone)]
pub(crate) enum Hidden {
    Nothing,
    /// Their targets are relative. They appear again when it is removed.
    Mounts(Vec<DirectoryBind>),
    /// It was made in another user namespace and stays.
    Locked,
}

impl Hidden {
    /// The number of all mounts in the list. None if they hide each other
    /// more than `levels` deep, which the stack of the kernel has to bear.
    pub fn count(list: &[DirectoryBind], levels: usize) -> Option<usize> {
        list.iter().try_fold(list.len(), |sum, bind| match &bind.hides {
            Self::Mounts(below) => Some(sum + Self::count(below, levels.checked_sub(1)?)?),
            _ => Some(sum),
        })
    }
}

static PRIVATE_MOUNTS: AtomicU32 = AtomicU32::new(0);

pub(crate) struct MountNamespace {
    pub id: u32,
    pub owner: Option<u32>,
    enabled: AtomicBool,
    /// Weak references allow a dead peer to drop its mounts immediately.
    /// Always lock the family before locking any member's binding table.
    pub family: Arc<Spinlock<Vec<Weak<MountNamespace>>>>,
    pub bindings: crate::sync::spinlock::Spinlock<alloc::vec::Vec<DirectoryBind>>,
    /// The IDs of all read-only mounts of /proc so far. A descriptor can
    /// outlive its mount. Lock `bindings` first.
    pub readonly_proc: Spinlock<Vec<u32>>,
}

impl core::fmt::Debug for MountNamespace {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("MountNamespace").field("id", &self.id).finish()
    }
}

impl MountNamespace {
    pub fn enable(&self) {
        if !self.enabled.swap(true, Ordering::AcqRel) {
            PRIVATE_MOUNTS.fetch_add(1, Ordering::AcqRel);
        }
    }

    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }

    pub fn active() -> bool {
        PRIVATE_MOUNTS.load(Ordering::Acquire) != 0
    }
}

impl Drop for MountNamespace {
    fn drop(&mut self) {
        if self.enabled() {
            PRIVATE_MOUNTS.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

/// One-shot map state shared by all descendants in a user namespace.
#[derive(Debug)]
pub struct UserNamespace {
    pub id: u32,
    pub uid: u16,
    pub gid: u16,
    depth: u8,
    state: AtomicU32,
    /// Own IDs as the parent scope sees them and as this one does.
    outside: [u32; 2],
    inside: [AtomicU32; 2],
}

impl UserNamespace {
    pub fn mapped(&self, user: bool) -> bool {
        self.state.load(Ordering::Acquire) & if user { MAPPED_UID } else { MAPPED_GID } != 0
    }

    pub fn mapping(&self, user: bool) -> (u32, u32) {
        let which = !user as usize;
        (self.inside[which].load(Ordering::Acquire), self.outside[which])
    }

    pub fn deny_groups(&self) -> bool {
        self.state
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |state| {
                (state & MAPPED_GID == 0).then_some(state | DENY_GROUPS)
            })
            .is_ok()
    }

    pub fn groups_denied(&self) -> bool {
        self.state.load(Ordering::Acquire) & DENY_GROUPS != 0
    }

    pub fn map(&self, user: bool, inside: u32, outside: u32, count: u32) -> bool {
        let which = !user as usize;
        if inside >= OVERFLOW as u32 || outside != self.outside[which] || count != 1
            || (!user && !self.groups_denied())
            || self.inside[which].compare_exchange(u32::MAX, inside, Ordering::AcqRel, Ordering::Acquire).is_err()
        {
            return false;
        }
        let bit = if user { MAPPED_UID } else { MAPPED_GID };
        self.state
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |state| {
                (state & bit == 0 && (user || state & DENY_GROUPS != 0)).then_some(state | bit)
            })
            .is_ok()
    }
}

/// Linux PID 1 is the init process of this scope. Other descendants keep
/// their system-wide allocation, which also makes identifiers unique in
/// every ancestor. A process outside the subtree has no visible number.
#[derive(Debug)]
pub struct PidNamespace {
    pub init: AtomicU32,
    parent: Option<Arc<PidNamespace>>,
    depth: u8,
    /// User namespace of its creator, 0 for the initial one.
    pub owner: u32,
}

impl PidNamespace {
    pub fn init_tid(&self) -> u32 {
        self.init.load(Ordering::Acquire)
    }

    pub fn contains(&self, mut other: Option<&Self>) -> bool {
        while let Some(node) = other {
            if core::ptr::eq(self, node) {
                return true;
            }
            other = node.parent.as_deref();
        }
        false
    }
}

/// Credentials copied at clone/fork. Dropping rights on one thread must not
/// mutate the namespace or grant a sibling the rights it already dropped.
#[derive(Clone, Debug)]
pub struct LinuxIdentity {
    // Linux threads share the creation mask. A separate fork takes a
    // snapshot, while exec keeps the process's current value.
    umask: Option<Arc<AtomicU16>>,
    /// Shared by all tasks using this address space, independently of CLONE_FS.
    pub(crate) oom_adj: Option<Arc<AtomicI16>>,
    pub scope: Option<Arc<UserNamespace>>,
    pub pids: Option<Arc<PidNamespace>>,
    /// unshare(CLONE_NEWPID) selects the namespace for future processes.
    /// The caller retains its own namespace until exit.
    pub child_pids: Option<Arc<PidNamespace>>,
    /// Shared by native anyOS and LXE callers. None is the initial stack.
    pub network: Option<Arc<crate::net::namespace::NetworkNamespace>>,
    pub(crate) uts: Option<Arc<crate::syscall::linux::objects::Uts>>,
    pub(crate) ipc: Option<Arc<crate::syscall::linux::objects::Ipc>>,
    pub(crate) devices: Option<super::device_groups::Membership>,
    pub(crate) mounts: Option<Arc<MountNamespace>>,
    pub root: Option<Arc<FsRoot>>,
    pub bounding: u64,
    pub root_effective: u64,
    pub root_permitted: u64,
    pub effective: u64,
    pub permitted: u64,
    pub keep_caps: bool,
    pub no_new_privs: bool,
    pub filters: Option<Arc<crate::syscall::linux::seccomp::Filters>>,
    /// macOS programs that locked themselves in.
    pub confined: Option<Arc<super::confinement::Confinement>>,
    pub dumpable: bool,
    /// Flags of personality(2)
    pub personality: u32,
    /// Sorted native GIDs, shared immutably across fork and exec. None
    /// keeps the launcher's groups. An explicit empty list drops them.
    pub groups: Option<Arc<[u16]>>,
    /// The sign-in that started this program, see `desktop_session`.
    desktop: u32,
    /// See `launch`. All that descend from a start have its number.
    launch: u64,
    /// Started by the tools of LXE for root, see `users::linux_admin`.
    administrator: bool,
    starter: Option<Arc<super::commands::Starter>>,
}

impl LinuxIdentity {
    pub const fn initial() -> Self {
        Self {
            umask: None,
            oom_adj: None,
            scope: None,
            pids: None,
            child_pids: None,
            network: None,
            uts: None,
            ipc: None,
            devices: None,
            mounts: None,
            root: None,
            bounding: SUPPORTED_CAPS,
            root_effective: ROOT_CAPS,
            root_permitted: ROOT_CAPS,
            effective: 0,
            permitted: 0,
            keep_caps: false,
            no_new_privs: false,
            filters: None,
            confined: None,
            dumpable: true,
            personality: 0,
            groups: None,
            desktop: 0,
            launch: 0,
            administrator: false,
            starter: None,
        }
    }

    /// Whether this program may become the user for programs of root.
    pub(crate) fn for_administrator(&self) -> bool {
        self.administrator && self.scope.is_none()
    }

    /// Only for the loader, before the program runs.
    pub(crate) fn set_for_administrator(&mut self) {
        self.administrator = true;
    }

    /// Programs of root run as an ordinary user. This is the sign-in of root
    /// that started them, or 0. It only decides whether the desktop may ask
    /// its user a question for them and never grants anything by itself.
    pub(crate) fn desktop_session(&self) -> u32 {
        self.desktop
    }

    /// Only for the loader, before the program runs.
    pub(crate) fn set_desktop_session(&mut self, session: u32) {
        self.desktop = session;
    }

    /// For any identity that does not come from the start of the program.
    pub(crate) fn leave_desktop(&mut self) {
        self.desktop = 0;
        self.administrator = false;
        self.starter = None;
    }

    /// Who started this program and its forebears, see `commands`. Programs of
    /// Windows and macOS have it as well.
    pub(crate) fn starter(&self) -> Option<&Arc<super::commands::Starter>> {
        self.starter.as_ref()
    }

    pub(crate) fn set_starter(&mut self, starter: Option<Arc<super::commands::Starter>>) {
        self.starter = starter;
    }

    /// Whether the program gave rights away to run something it does not trust.
    pub(crate) fn locked_in(&self) -> bool {
        self.scope.is_some() || self.filters.is_some() || self.confined.is_some() || self.sealed()
    }

    pub fn launch(&self) -> u64 {
        self.launch
    }

    pub fn init_fs(&mut self) {
        if self.launch == 0 { self.launch = super::launch::next(); }
        self.root.get_or_insert_with(|| FsRoot::new(false));
        self.oom_adj.get_or_insert_with(|| Arc::new(AtomicI16::new(0)));
        if self.devices.is_none() { self.devices = super::device_groups::Membership::new(); }
        self.umask.get_or_insert_with(|| Arc::new(AtomicU16::new(0o022)));
        // A fresh LXE launch owns a private table, shared with threads
        // and fork descendants. Keep ordinary programs on the fast path
        // until a mount operation actually needs the table.
        if self.mounts.is_none() && self.scope.is_none() {
            if let Ok(id) = NEXT_ID.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1)) {
                self.mounts = Some(Arc::new(MountNamespace {
                    id,
                    owner: None,
                    enabled: AtomicBool::new(false),
                    family: Arc::new(Spinlock::new(Vec::new())),
                    bindings: crate::sync::spinlock::Spinlock::new(alloc::vec::Vec::new()),
                    readonly_proc: Spinlock::new(Vec::new()),
                }));
            }
        }
    }

    /// Equal for all tasks that share umask and working directory.
    pub fn fs_sharers(&self) -> Option<*const AtomicU16> {
        self.umask.as_ref().map(Arc::as_ptr)
    }

    pub fn umask(&self) -> u16 {
        self.umask.as_ref().map_or(0o022, |mask| mask.load(Ordering::Relaxed))
    }

    pub fn set_umask(&mut self, mask: u16) -> u16 {
        self.umask.get_or_insert_with(|| Arc::new(AtomicU16::new(0o022)))
            .swap(mask & 0o777, Ordering::Relaxed)
    }

    pub fn nest(&self, uid: u16, gid: u16) -> Option<Self> {
        if uid == 0 || gid == 0 {
            return None;
        }
        let (depth, state) = if let Some(parent) = self.scope.as_ref() {
            if !parent.mapped(true) || !parent.mapped(false) || parent.depth >= 32 {
                return None;
            }
            (
                parent.depth + 1,
                if parent.groups_denied() {
                    DENY_GROUPS
                } else {
                    0
                },
            )
        } else {
            (1, 0)
        };
        let id = NEXT_ID
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .ok()?;
        Some(Self {
            umask: Some(Arc::new(AtomicU16::new(self.umask()))),
            oom_adj: self.oom_adj.clone(),
            pids: self.pids.clone(),
            child_pids: self.child_pids.clone(),
            network: self.network.clone(),
            uts: self.uts.clone(),
            ipc: self.ipc.clone(),
            devices: self.devices.clone(),
            mounts: self.mounts.clone(),
            root: Some(FsRoot::new(self.sealed())),
            scope: Some(Arc::new(UserNamespace {
                id,
                uid,
                gid,
                depth,
                state: AtomicU32::new(state),
                outside: [self.shown(true, uid), self.shown(false, gid)],
                inside: [AtomicU32::new(u32::MAX), AtomicU32::new(u32::MAX)],
            })),
            bounding: self.bounding,
            root_effective: 0,
            root_permitted: 0,
            effective: LOCAL_CAPS & self.bounding,
            permitted: LOCAL_CAPS & self.bounding,
            keep_caps: false,
            no_new_privs: self.no_new_privs,
            filters: self.filters.clone(),
            confined: self.confined.clone(),
            dumpable: self.dumpable,
            personality: self.personality,
            groups: self.groups.clone(),
            desktop: 0,
            launch: self.launch,
            administrator: false,
            starter: None,
        })
    }

    pub fn sealed(&self) -> bool {
        self.root
            .as_ref()
            .is_some_and(|s| s.0.load(Ordering::Acquire))
    }

    pub fn oom_score_adj(&self) -> i16 {
        self.oom_adj.as_ref().map_or(0, |adj| adj.load(Ordering::Acquire))
    }

    pub fn copy_oom_score(&mut self) {
        self.oom_adj = Some(Arc::new(AtomicI16::new(self.oom_score_adj())));
    }

    pub fn forked(&self) -> Self {
        let mut copy = self.clone();
        copy.umask = Some(Arc::new(AtomicU16::new(self.umask())));
        if self.root.is_some() {
            copy.root = Some(FsRoot::new(self.sealed()));
        }
        copy
    }

    pub fn unshare_pids(&mut self, euid: u32) -> bool {
        let own = self.pids.clone();
        if !self.nest_pids(euid) { return false; }
        self.child_pids = core::mem::replace(&mut self.pids, own);
        true
    }

    pub fn nest_pids(&mut self, euid: u32) -> bool {
        let depth = self.pids.as_ref().map_or(1, |ns| ns.depth + 1);
        // Sealing a filesystem root does not revoke the local capability
        // to create a private PID namespace. A nested child inherits the
        // same seal and cannot acquire a broader filesystem view.
        let allowed = if self.scope.is_some() {
            self.effective & CAP_SYS_ADMIN != 0
        } else {
            self.may_admin_mounts(euid)
        };
        if depth > 32 || !allowed {
            return false;
        }
        self.pids = Some(Arc::new(PidNamespace {
            init: AtomicU32::new(0),
            parent: self.pids.take(),
            depth,
            owner: self.scope.as_ref().map_or(0, |user| user.id),
        }));
        true
    }

    /// Only authorizes changes to an LXE-private table. Native mounts and
    /// the initial filesystem view are outside this permission.
    pub fn may_admin_mounts(&self, euid: u32) -> bool {
        !self.sealed() && match self.scope {
            None => euid == 0 && self.root_effective & CAP_SYS_ADMIN != 0,
            Some(_) => self.effective & CAP_SYS_ADMIN != 0,
        }
    }

    pub fn copy_mounts(&mut self, euid: u32) -> bool {
        let owner = self.scope.as_ref().map(|ns| ns.id);
        if !self.may_admin_mounts(euid) {
            return false;
        }
        let Ok(id) = NEXT_ID.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1)) else {
            return false;
        };
        let family = self.mounts.as_ref().map(|ns| ns.family.clone())
            .unwrap_or_else(|| Arc::new(Spinlock::new(Vec::new())));
        let mut members = family.lock();
        let mut bindings = self.mounts.as_ref().map(|ns| ns.bindings.lock().clone()).unwrap_or_default();
        if self.mounts.as_ref().is_some_and(|ns| ns.owner != owner) {
            bindings.iter_mut().filter(|b| matches!(b.hides, Hidden::Mounts(_))).for_each(|b| b.hides = Hidden::Locked);
        }
        let shared = bindings.iter().any(|entry| entry.shared != 0 || entry.master != 0);
        // Crossing user scopes needs a one-way slave relationship. Never
        // allow a less privileged child to mount back into its parent.
        if shared && self.mounts.as_ref().is_some_and(|ns| ns.owner != owner) {
            return false;
        }
        PRIVATE_MOUNTS.fetch_add(1, Ordering::AcqRel);
        let copy = Arc::new(MountNamespace {
            id,
            owner,
            enabled: AtomicBool::new(true),
            family: family.clone(),
            bindings: Spinlock::new(bindings),
            readonly_proc: Spinlock::new(self.mounts.as_ref().map(|ns| ns.readonly_proc.lock().clone()).unwrap_or_default()),
        });
        if shared {
            members.retain(|p| p.strong_count() != 0);
            members.push(Arc::downgrade(&copy));
        }
        self.mounts = Some(copy);
        true
    }

    pub fn is_init(&self, tid: u32) -> bool {
        self.pids.as_ref().is_some_and(|p| p.init_tid() == tid)
    }

    /// The number under which programs in this scope see a native ID.
    pub fn shown(&self, user: bool, id: u16) -> u32 {
        match self.scope.as_ref() {
            Some(ns) if self.display(user, id) == id && ns.mapped(user) => ns.inside[!user as usize].load(Ordering::Acquire),
            _ => self.display(user, id) as u32,
        }
    }

    /// The native ID behind a number that a program in this scope names.
    pub fn native(&self, user: bool, shown: u32) -> Option<u16> {
        match self.scope.as_ref() {
            None => u16::try_from(shown).ok(),
            Some(ns) => (ns.mapped(user) && shown == ns.inside[!user as usize].load(Ordering::Acquire))
                .then_some(if user { ns.uid } else { ns.gid }),
        }
    }

    /// The native ID for permission checks, or the overflow ID if unmapped.
    pub fn display(&self, user: bool, id: u16) -> u16 {
        match self.scope.as_ref() {
            None => id,
            Some(ns) if ns.mapped(user) && id == if user { ns.uid } else { ns.gid } => id,
            _ => OVERFLOW,
        }
    }

    /// Keep a temporary UID switch distinct from relinquishing every root
    /// identity. A switch back to a saved root UID must respect intervening
    /// capset drops. Scoped IDs cannot change to a different mapping here.
    pub fn uid_transition(&mut self, old: [u16; 3], new: [u16; 3]) {
        if new.iter().any(|&uid| uid != 0 && uid != DESKTOP_USER) {
            self.leave_desktop();
        }
        if self.scope.is_some() || old == new {
            return;
        }
        if old[1] == 0 && new[1] != 0 {
            self.effective = 0;
            self.permitted = self.root_permitted;
            self.root_effective = 0;
        }
        if old.contains(&0) && !new.contains(&0) && !self.keep_caps {
            self.permitted = 0;
            self.effective = 0;
        }
        if old[1] != 0 && new[1] == 0 {
            self.root_permitted &= self.permitted;
            self.root_effective = self.root_permitted;
            self.effective = 0;
            self.permitted = 0;
        }
        if !new.contains(&0) {
            self.root_permitted = 0;
            self.root_effective = 0;
        }
    }

    pub fn exec(&mut self) {
        self.keep_caps = false;
        // A bounding-set drop is inherited immediately. Only exec removes
        // the corresponding active authority from an existing root task.
        self.root_permitted &= self.bounding;
        self.root_effective &= self.root_permitted;
        self.permitted = 0;
        self.effective = 0;
        self.dumpable = true;
    }
}
