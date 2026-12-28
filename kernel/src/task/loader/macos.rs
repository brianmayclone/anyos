//! Start of macOS programs (MXE).
//!
//! The kernel does not read Mach-O files, on purpose. It starts one Linux
//! program that belongs to the system, the MXE host, and that maps the macOS
//! program in user space (`libs/libmacho`, `system/mxe/runtime`). A damaged or
//! malicious file therefore never meets a parser with the rights of the
//! kernel. The image of the host itself goes the way of all Linux programs,
//! see `linux`. Their system calls are in `syscall::macos`, their access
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

/// Where the program is that the host of macOS programs loads with these
/// arguments, `HOST [--argv0 NAME] PROGRAM ...`. The host gets the path without
/// links, so it cannot load another file than the one that is meant here. The
/// program still sees the name that it was started with.
#[cfg(target_arch = "x86_64")]
pub(super) fn mac_program(argv: &mut Vec<String>, envp: &[String]) -> String {
    let mut cwd = [0u8; 512];
    let len = crate::task::scheduler::current_thread_cwd(&mut cwd);
    mac_program_in(core::str::from_utf8(&cwd[..len]).unwrap_or("/"), argv, envp)
}

#[cfg(target_arch = "x86_64")]
fn mac_program_in(cwd: &str, argv: &mut Vec<String>, envp: &[String]) -> String {
    const NAMED: &str = "--argv0";
    if argv.len() < 2 {
        return MXE_HOST.into(); // it only says how to use it
    }
    if argv[1] != NAMED || argv.len() < 4 {
        let name = argv[1].clone();
        argv.splice(1..1, [NAMED.into(), name]);
    }
    let whole = |path: &str| if path.starts_with('/') { path.into() } else { alloc::format!("{cwd}/{path}") };
    argv[3] = crate::task::app_id::real_path(&whole(&argv[3]));
    // With other libraries it is not the program that decides what happens.
    let libraries = envp.iter().find_map(|e| e.strip_prefix("MXE_ROOT="));
    libraries.map_or_else(|| argv[3].clone(), |folder| crate::task::app_id::real_path(&whole(folder)))
}

#[cfg(all(target_arch = "x86_64", feature = "kunit"))]
pub(crate) fn test_mac_program(ctx: &mut crate::kunit::TestContext) {
    let (good, own) = ("/Applications/Good.app/Contents/MacOS/Good", "/Users/a/tool");
    for (words, env, place, last) in [
        (&["h", good, "x"][..], "", good, good),
        (&["h", "--argv0", good, own, "x"], "", own, own),
        (&["h", "--argv0", good], "", "/Users/a/--argv0", "/Users/a/--argv0"),
        (&["h", "--argv0"], "", "/Users/a/--argv0", "/Users/a/--argv0"),
        (&["h", "tool"], "", own, own),
        (&["h", "../a/./tool"], "", own, own),
        (&["h", good], "MXE_ROOT=/Users/a/lib", "/Users/a/lib", good),
        (&["h", good], "MXE_ROOT=lib", "/Users/a/lib", good),
        (&["h", good], "MXE_ROOT=", "/Users/a", good),
    ] {
        let mut argv: Vec<String> = words.iter().map(|w| (*w).into()).collect();
        let found = mac_program_in("/Users/a", &mut argv, &[env.into()]);
        ctx.expect_true(found == place && argv[1] == "--argv0" && argv[3] == last, "the file that the host loads");
    }
    let mut argv = alloc::vec!["h".into()];
    ctx.expect_true(mac_program_in("/", &mut argv, &[]) == MXE_HOST && argv.len() == 1, "nothing to load");
}
