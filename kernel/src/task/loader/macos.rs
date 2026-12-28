//! Start of macOS programs (MXE).
//!
//! The kernel does not read Mach-O files, on purpose. It starts one Linux
//! program that belongs to the system, the MXE host, and that maps the macOS
//! program in user space (`libs/libmacho`, `system/mxe/runtime`). A damaged or
//! malicious file therefore never meets a parser with the rights of the
//! kernel. The image of the host itself goes the way of all Linux programs,
//! see `linux`. Their system calls are in `syscall::linux::mac`, their access
//! to files in `fs::vfs::foreign`, and the whole layer in
//! `docs/mxe/architecture.md`.
use alloc::string::String;
use alloc::vec::Vec;

/// The only program that a process of this type can be.
pub(crate) const MXE_HOST: &str = "/System/mxe/bin/mxe-host";

/// Whether a process of this type may replace itself with `path`.
pub(super) fn may_exec(path: &str) -> bool {
    path == MXE_HOST
}

/// Arguments and environment of a program in the MXE host.
pub(super) struct MacStart {
    pub argv: Vec<String>,
    pub envp: Vec<String>,
}

/// Start the MXE host. It maps the macOS program itself, in user space.
pub(crate) fn spawn_mac(
    args: Vec<String>, envp: Vec<String>, stdio: super::SpawnStdio,
) -> Result<u32, &'static str> {
    let program = args.first().ok_or("MXE: no program")?;
    let name = String::from(program.rsplit('/').next().unwrap_or("mxe"));
    if !crate::fs::vfs::tmpfs::native_path(MXE_HOST) {
        return Err("MXE: invalid host");
    }
    let mut argv = alloc::vec!["mxe-host".into()];
    argv.extend(args);
    #[cfg(target_arch = "x86_64")]
    return super::linux::load_and_run_with_args_x86_64(
        MXE_HOST, &name, "", stdio, false, None, None, Some(MacStart { argv, envp }),
    );
    #[cfg(not(target_arch = "x86_64"))]
    {
        let _ = (name, argv, envp, stdio);
        Err("MXE: x86-64 required")
    }
}
