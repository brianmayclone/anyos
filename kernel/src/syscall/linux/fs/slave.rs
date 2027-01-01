//! Attribute changes for live Unix98 slave names.
use super::*;

fn change_slave(path: &str, id: u32, change: impl Fn(Owner, u16) -> Result<(u16, u16, u16), i32>) -> u64 {
    use crate::ipc::pty::Endpoint;
    loop {
        if mounts::readonly(path) {
            return linux_err(30); // EROFS
        }
        let Some((uid, gid, instance, _)) = Endpoint::owner(id, true) else {
            return linux_err(ENOENT);
        };
        let old = (uid, gid, instance.mode);
        let new = match change(Owner { uid, gid }, instance.mode) {
            Ok(new) => new,
            Err(errno) => return linux_err(errno),
        };
        match Endpoint::update_slave(id, old, new) {
            Some(true) => return 0,
            Some(false) => {}
            None => return linux_err(ENOENT),
        }
        // The metadata changed while permissions were checked. Keep the
        // original endpoint ID, but recompute both the rights and the change.
        // No PTY lock is held while giving another task a turn.
        if crate::task::scheduler::current_signal_interrupts_io() {
            return linux_err(EINTR);
        }
        crate::task::scheduler::schedule();
    }
}

pub(super) fn chmod(path: &str, id: u32, mode: u64) -> u64 {
    change_slave(path, id, |owner, _| {
        use crate::task::{linux_identity::CAP_FOWNER, scheduler};
        if owner.uid != scheduler::current_thread_uid() && !scheduler::linux_capable(CAP_FOWNER) {
            return Err(EPERM);
        }
        Ok((owner.uid, owner.gid, settable_mode(mode, owner.gid) as u16 & 0o7777))
    })
}

pub(super) fn chown(path: &str, id: u32, uid: u32, gid: u32) -> u64 {
    change_slave(path, id, |old, mode| {
        // Terminal owners are real IDs, even when the owner is root.
        let (uid, gid) = checked_owner(old, old.uid, uid, gid)?.unwrap_or((old.uid, old.gid));
        Ok((uid, gid, mode))
    })
}
