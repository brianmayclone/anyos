// SPDX-License-Identifier: MIT
//! Driver packages of setup programs, for `newdev.dll`.
//!
//! An administrator approved the setup, see `windows_setup`. It still gets no
//! right in the kernel: a fixed program of anyOS reads the package, wants the
//! signature of Microsoft for every file and stores its own copy.
use crate::syscall;
use crate::task::{loader, scheduler, users::windows_setup};

const HELPER: &str = "/System/bin/driverctl";
/// Set in every answer of the helper
const ANSWER: u64 = 0x100;

/// Only names that arrive as one argument
fn plain(path: &str) -> bool {
    path.starts_with('/') && path.len() < 1024 && !path.chars().any(|c| c < ' ' || c == '"')
}

/// Install the package of an INF and wait. 0 if the caller may not do this,
/// else the status of the helper with `ANSWER`.
pub(super) fn install(path: u64) -> u64 {
    if !windows_setup::manages()
        || !syscall::syscall_capability_allowed(syscall::SYS_SPAWN)
        || super::restrict::spawn_forbidden()
    {
        return 0;
    }
    let native = super::read_wxe_string(path, true).and_then(|name| super::dos_path_to_native(&name));
    let Some(native) = native.filter(|p| plain(p)) else { return 0 };
    // The caller may only name what it can see.
    if super::files::query_stat(&native).is_err() {
        return 0;
    }
    let line = alloc::format!("driverctl package-setup \"{native}\"");
    match loader::load_as_root(HELPER, "driverctl", &line, "/", loader::SpawnStdio::NONE, None) {
        Ok(tid) => ANSWER | u64::from(scheduler::waitpid(tid) & 0xff),
        Err(why) => {
            crate::serial_println!("wxe: the driver package is not installed: {}", why);
            0
        }
    }
}

#[cfg(feature = "kunit")]
pub(crate) fn test(ctx: &mut crate::kunit::TestContext) {
    ctx.expect_true(plain("/System/var/wxe/drive_c/a b/x.inf"), "a name with a space");
    for bad in ["x.inf", "/a\"b.inf", "/a\nb.inf", ""] {
        ctx.expect_true(!plain(bad), "not one argument");
    }
}
