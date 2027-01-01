// SPDX-License-Identifier: MIT
//! Names that go with the last handle of a file. Who asked for it needs the right
//! to delete, and the name goes with these rights, whoever closes the file.
use super::files;
use crate::fs::vfs;
use crate::task::{restriction::Restriction, scheduler};
use alloc::{string::String, vec::Vec};

/// User, group and limits of the thread that asked
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Who(u16, u16, Restriction);

impl Who {
    /// The caller, if it may delete `path`
    pub(super) fn asks(path: &str) -> Result<Self, u32> {
        files::may_edit(path, false)?;
        Ok(Self::now())
    }
    fn now() -> Self {
        let (uid, gid, limits) = scheduler::current_thread_credentials();
        Self(uid, gid, limits)
    }
}

pub(super) struct Name {
    pub(super) path: String,
    pub(super) who: Who,
}

impl Name {
    /// Nobody is there any more to hear of a failure.
    pub(super) fn delete(self) {
        let Who(uid, gid, limits) = self.who;
        // The system cleans up for a program that was ended.
        let system = scheduler::current_thread_is_root();
        if system && !scheduler::run_thread_as(uid, gid, limits, 0, 0) {
            return;
        }
        // A service that asked as somebody else and closes as itself has other rights.
        if !system && Who::now() != self.who {
            return;
        }
        if files::may_edit(&self.path, false).is_ok() {
            let _ = vfs::shm::unlink(&self.path);
        }
        if system {
            scheduler::set_thread_limits(scheduler::current_tid(), None, 0);
        }
    }
}

pub(super) fn delete(names: Vec<Name>) {
    names.into_iter().for_each(Name::delete);
}

#[cfg(feature = "kunit")]
pub(crate) fn test(ctx: &mut crate::kunit::TestContext) {
    use crate::fs::{file::FileFlags, vfs::extent_test::{on_test_volume, MOUNT}};
    const USER: u16 = 1234;
    // `closes`: who ends, if not the system for it
    for (name, owner, closes, goes) in [
        ("system", 0, None, false), ("user", USER, None, true), ("user itself", USER, Some(USER), true),
        ("somebody else", USER + 1, Some(USER + 1), false),
    ] {
        let result = on_test_volume(|| {
            let folder = alloc::format!("{MOUNT}/{name}");
            let path = alloc::format!("{folder}/file");
            vfs::mkdir(&folder)?;
            let flags = FileFlags { write: true, create: true, ..FileFlags::READ_ONLY };
            vfs::close(vfs::open_posix(&path, flags, None)?)?;
            vfs::set_mode(&folder, 0xf11)?;
            vfs::set_owner(&folder, owner, owner)?;
            vfs::stat(&path)?;
            let names = alloc::vec![Name { path: path.clone(), who: Who(USER, USER, Restriction::NONE) }];
            if let Some(uid) = closes {
                scheduler::run_thread_as(uid, uid, Restriction::NONE, 0, 0);
            }
            delete(names);
            if closes.is_some() {
                scheduler::set_thread_limits(scheduler::current_tid(), None, 0);
            }
            Ok::<_, vfs::FsError>(vfs::stat(&path).is_err())
        });
        match result {
            Some(Ok(gone)) => ctx.expect_true(gone == goes, name),
            Some(Err(error)) => {
                crate::serial_println!("names of ended programs: {:?}", error);
                ctx.expect_true(false, "the files of the test");
            }
            None => ctx.expect_true(false, "the volume of the test"),
        }
        ctx.expect_true(scheduler::current_thread_is_root(), "the system is itself again");
    }
}
