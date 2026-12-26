//! UTS and IPC namespace handles. Forked identities and open nsfs
//! descriptors both own a reference to the same namespace object.
use super::*;
use crate::{
    fs::fd_table::FdKind,
    sync::spinlock::Spinlock,
    task::{linux_identity::LinuxIdentity, scheduler},
};
use alloc::sync::Arc;
use core::sync::atomic::{AtomicU32, Ordering};

pub(super) const NEWUTS: u64 = 0x0400_0000;
pub(super) const NEWIPC: u64 = 0x0800_0000;
pub(super) const FLAGS: u64 = NEWUTS | NEWIPC;
pub(super) const UTS: u16 = 148;
pub(super) const IPC: u16 = 149;
static NEXT: AtomicU32 = AtomicU32::new(1);

fn next() -> Result<u32, i32> {
    NEXT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
        .map_err(|_| ENOMEM)
}

type Names = [[u8; 64]; 2];

pub(crate) struct Uts {
    id: u32,
    names: Spinlock<Names>,
}

impl core::fmt::Debug for Uts {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_tuple("Uts").field(&self.id).finish()
    }
}

#[derive(Debug)]
pub(crate) struct Ipc(u32, pub(super) mqueue::Set);
impl Drop for Ipc {
    fn drop(&mut self) {
        ipc::release_namespace(self.0);
        #[cfg(target_arch = "x86_64")]
        crate::ipc::shared_memory::sysv::release_namespace(self.0);
    }
}

pub(super) fn names() -> Names {
    if let Some(ns) = scheduler::current_linux_identity().uts {
        return *ns.names.lock();
    }
    let mut name = [0; 64];
    name[..5].copy_from_slice(b"anyos");
    [name; 2]
}

pub(super) fn set_name(ptr: u64, len: u64, domain: bool) -> u64 {
    if len > 64 {
        return linux_err(EINVAL);
    }
    // Never change a name outside the caller's private UTS namespace.
    let identity = scheduler::current_linux_identity();
    if !netns::authorized() {
        return linux_err(EPERM);
    }
    let Some(uts) = identity.uts else {
        return linux_err(EPERM);
    };
    let mut name = [0u8; 64];
    if len != 0 {
        let Some(value) = handlers::helpers::copy_user_bytes(ptr, len as usize, 64) else {
            return linux_err(EFAULT);
        };
        name[..value.len()].copy_from_slice(&value);
    }
    uts.names.lock()[domain as usize] = name;
    0
}

pub(super) fn create(id: &mut LinuxIdentity, flags: u64) -> Result<(), i32> {
    if flags & FLAGS == 0 {
        return Ok(());
    }
    let fresh_user = flags & super::namespace::CLONE_NEWUSER != 0;
    if !netns::may_create(fresh_user.then_some(id)) {
        return Err(EPERM);
    }
    if flags & NEWUTS != 0 {
        id.uts = Some(Arc::new(Uts {
            id: next()?,
            names: Spinlock::new(names()),
        }));
    }
    if flags & NEWIPC != 0 {
        id.ipc = Some(Arc::new(Ipc(next()?, mqueue::Set::new())));
    }
    Ok(())
}

/// The number of the IPC namespace, 0 for the first one.
pub(crate) fn ipc_space(identity: &LinuxIdentity) -> u32 {
    identity.ipc.as_ref().map_or(0, |v| v.0)
}

pub(super) fn current(file: u16) -> u32 {
    let identity = scheduler::current_linux_identity();
    match file {
        IPC => identity.ipc.map_or(0, |v| v.0),
        UTS => identity.uts.map_or(0, |v| v.id),
        _ => 0,
    }
}

enum Object {
    Ipc(Arc<Ipc>),
    Uts(Arc<Uts>),
}
struct Pin {
    id: u32,
    file: u16,
    object: Object,
    count: usize,
}
static PINS: Spinlock<Vec<Pin>> = Spinlock::new(Vec::new());

pub(super) fn pin(file: u16, id: u32) -> bool {
    if id == 0 {
        return true;
    }
    let identity = scheduler::current_linux_identity();
    let value = match file {
        IPC => identity.ipc.filter(|v| v.0 == id).map(Object::Ipc),
        UTS => identity.uts.filter(|v| v.id == id).map(Object::Uts),
        _ => None,
    };
    let Some(object) = value else {
        return false;
    };
    let mut pins = PINS.lock();
    if let Some(pin) = pins.iter_mut().find(|p| p.id == id && p.file == file) {
        pin.count += 1;
    } else {
        pins.push(Pin {
            id,
            file,
            object,
            count: 1,
        });
    }
    true
}

pub(super) fn retain(file: u16, id: u32) -> bool {
    if id == 0 {
        return true;
    }
    let mut pins = PINS.lock();
    let Some(pin) = pins.iter_mut().find(|p| p.file == file && p.id == id) else {
        return false;
    };
    pin.count += 1;
    true
}

pub(super) fn release(file: u16, id: u32) {
    if id == 0 {
        return;
    }
    let mut pins = PINS.lock();
    if let Some(i) = pins.iter().position(|p| p.file == file && p.id == id) {
        pins[i].count -= 1;
        if pins[i].count == 0 {
            let removed = pins.swap_remove(i);
            drop(pins);
            drop(removed);
        }
    }
}

pub(super) fn setns(fd: u32, flags: u64) -> Result<u32, i32> {
    let entry = scheduler::current_fd_get(fd).ok_or(EBADF)?;
    let FdKind::LinuxProc {
        file: file @ (UTS | IPC),
        pid: id,
        ..
    } = entry.kind
    else {
        return netns::setns(fd, flags);
    };
    if flags != 0 && Some(flags) != namespace_type(file) {
        return Err(EINVAL);
    }
    if !netns::authorized() {
        return Err(EPERM);
    }
    let mut identity = scheduler::current_linux_identity();
    if id == 0 {
        if file == UTS {
            identity.uts = None;
        } else {
            identity.ipc = None;
        }
    } else {
        let pins = PINS.lock();
        let pin = pins
            .iter()
            .find(|p| p.file == file && p.id == id)
            .ok_or(EBADF)?;
        match &pin.object {
            Object::Uts(ns) => identity.uts = Some(ns.clone()),
            Object::Ipc(ns) => identity.ipc = Some(ns.clone()),
        }
    }
    scheduler::set_linux_identity(scheduler::current_tid(), identity);
    Ok(id)
}
