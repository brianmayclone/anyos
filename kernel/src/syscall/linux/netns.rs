//! Network namespace handles shared by LXE nsfs and native network commands.
//! A descriptor carries a stable namespace ID. Only a pinned descriptor
//! grants entry, never an ID supplied by the caller.
use super::*;
use crate::{
    fs::fd_table::{FdFlags, FdKind},
    net::namespace::NetworkNamespace,
    sync::spinlock::Spinlock,
    task::scheduler,
};
use alloc::sync::Arc;

pub(super) const CLONE_NEWNET: u64 = 0x4000_0000;
type Network = Arc<NetworkNamespace>;

struct Pin {
    network: Network,
    count: usize,
}

// LinuxProc and LinuxSocket entries are Copy. Keep one strong reference
// until the last fd or socket pin has gone. ID zero is the initial stack.
static PINS: Spinlock<Vec<Pin>> = Spinlock::new(Vec::new());

pub(super) fn current_id() -> u32 {
    scheduler::current_network_namespace().map_or(0, |n| n.id())
}

pub(super) fn pin_current() -> u32 {
    let Some(network) = scheduler::current_network_namespace() else {
        return 0;
    };
    let id = network.id();
    let mut pins = PINS.lock();
    if let Some(pin) = pins.iter_mut().find(|p| p.network.id() == id) {
        pin.count += 1;
    } else {
        pins.push(Pin { network, count: 1 });
    }
    id
}

/// Hold a network stack across the lifetime of a named nsfs bind.
pub(crate) struct Binding {
    pub id: u32,
}

impl Binding {
    pub fn new(id: u32) -> Result<Arc<Self>, i32> {
        acquire(id)?;
        Ok(Arc::new(Self { id }))
    }
}

impl Drop for Binding {
    fn drop(&mut self) {
        unpin(self.id);
    }
}

pub(super) fn acquire(id: u32) -> Result<(), i32> {
    if id == current_id() {
        pin_current();
        Ok(())
    } else if retain(LINUX_PROC_NS_NET, id) {
        Ok(())
    } else {
        Err(ENOENT)
    }
}

pub(crate) fn retain(file: u16, id: u32) -> bool {
    if file != LINUX_PROC_NS_NET || id == 0 {
        return true;
    }
    let mut pins = PINS.lock();
    let Some(pin) = pins.iter_mut().find(|p| p.network.id() == id) else {
        return false;
    };
    pin.count += 1;
    true
}

pub(crate) fn release(file: u16, id: u32) {
    if file == LINUX_PROC_NS_NET {
        unpin(id);
    }
}

pub(super) fn unpin(id: u32) {
    if id == 0 {
        return;
    }
    let mut pins = PINS.lock();
    let Some(i) = pins.iter().position(|p| p.network.id() == id) else {
        return;
    };
    pins[i].count -= 1;
    if pins[i].count == 0 {
        let retired = pins.swap_remove(i);
        drop(pins);
        drop(retired);
    }
}

pub(super) fn lookup(id: u32) -> Result<Option<Network>, i32> {
    if id == 0 {
        return Ok(None);
    }
    PINS.lock()
        .iter()
        .find(|p| p.network.id() == id)
        .map(|p| Some(p.network.clone()))
        .ok_or(EBADF)
}

pub(super) fn authorized() -> bool {
    let identity = scheduler::current_linux_identity();
    identity.scope.is_none() && identity.may_admin_mounts(scheduler::current_thread_uid() as u32)
}

/// A combined NEWUSER request creates the user namespace first. Its
/// local capabilities may authorize new private namespaces in the same
/// request, never access to an existing namespace via setns.
pub(super) fn may_create(fresh_user: Option<&crate::task::linux_identity::LinuxIdentity>) -> bool {
    match fresh_user {
        Some(id) => id.scope.is_some() && id.may_admin_mounts(current_linux_id(true)),
        None => authorized(),
    }
}

pub(super) fn create(fresh_user: Option<&crate::task::linux_identity::LinuxIdentity>) -> Result<Network, i32> {
    if !may_create(fresh_user) {
        return Err(EPERM);
    }
    let owner = fresh_user.and_then(|id| id.scope.as_ref()).map_or(0, |user| user.id);
    NetworkNamespace::create(owner).ok_or(ENOMEM)
}

pub(super) fn setns(fd: u32, kind: u64) -> Result<u32, i32> {
    if kind != 0 && kind != CLONE_NEWNET {
        return Err(EINVAL);
    }
    let entry = scheduler::current_fd_get(fd).ok_or(EBADF)?;
    let FdKind::LinuxProc {
        file: LINUX_PROC_NS_NET,
        pid: id,
        ..
    } = entry.kind
    else {
        return Err(EINVAL);
    };
    if !authorized() {
        return Err(EPERM);
    }
    let next = lookup(id)?;
    scheduler::set_current_network_namespace(next);
    Ok(id)
}

fn open() -> Result<u32, i32> {
    let id = pin_current();
    let kind = FdKind::LinuxProc {
        file: LINUX_PROC_NS_NET,
        pid: id,
        position: 0,
        mount: 0,
    };
    let flags = FdFlags {
        cloexec: true,
        ..Default::default()
    };
    scheduler::current_fd_alloc_flags(kind, flags).ok_or_else(|| {
        unpin(id);
        EMFILE
    })
}

pub(crate) fn native(op: u32, arg: u64) -> u32 {
    match op {
        18 => Ok(current_id()),
        19 => create(None).map(|network| {
            let id = network.id();
            scheduler::set_current_network_namespace(Some(network));
            id
        }),
        20 => open(),
        21 => setns(arg as u32, CLONE_NEWNET),
        _ => Err(EINVAL),
    }
    .unwrap_or(u32::MAX)
}
