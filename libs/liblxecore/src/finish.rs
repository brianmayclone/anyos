//! What the scripts of Debian's packages would set up after an installation.
use super::{office, run_ldconfig, run_linux_process};
use crate::{
    caches::{if_still_needed, unfinished, TOOLS},
    config::LxeConfig,
    daemon,
    rootfs::{file_size, linux_path_in_rootfs, path_exists, write_bytes_atomic},
};
use alloc::format;
use anyos_std::{authorization::Action, fs};

// LXE extracts archives without running Debian maintainer scripts. Do the
// toolkit setup once under the same write lease, regardless of the frontend.
pub(super) fn finish_install(config: &LxeConfig, changed: bool) -> bool {
    if !write_caches(config, changed) {
        return false;
    }
    if let Err(tool) = crate::tex::configure(config, |path, args| run_linux_process(config, "lxe apt", path, args) == Some(0)) {
        log_warn!("lxe apt: {} failed, LaTeX may not work", tool);
    }
    publish(config)
}

fn write_caches(config: &LxeConfig, changed: bool) -> bool {
    crate::rootfs::repair_tool_links(&config.rootfs);
    let installed =
        |name| crate::rootfs::file_size(&linux_path_in_rootfs(&config.rootfs, name)) != 0;
    if (changed || !installed("/etc/ld.so.cache"))
        && (installed("/usr/sbin/ldconfig") || installed("/sbin/ldconfig"))
        && !run_ldconfig(config)
    {
        return false;
    }
    if !office::configure(config) {
        return false;
    }
    for (tool, args, cache) in TOOLS {
        if installed(tool)
            && (changed || !installed(cache))
            && (args.is_empty()
                || args.starts_with('-')
                || path_exists(&linux_path_in_rootfs(&config.rootfs, args)))
        {
            // One sync covers all files. Waiting for the disk after each one
            // of the types takes minutes on a slow or busy one.
            let args = alloc::format!("PKGSYSTEM_ENABLE_FSYNC=0 {tool} {args}");
            let env = linux_path_in_rootfs(&config.rootfs, "/usr/bin/env");
            if run_linux_process(config, "lxe apt", &env, args.trim_end()) != Some(0) {
                log_warn!("lxe apt: {} failed", tool);
                fs::sync();
                return false;
            }
        }
    }
    true
}

fn publish(config: &LxeConfig) -> bool {
    // These tools ran with the account that installs. The files are for all.
    for cache in ["/etc/ld.so.cache", "/usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0/2.10.0/loaders.cache",
        "/usr/share/glib-2.0/schemas/gschemas.compiled", "/usr/share/mime", "/var/cache/fontconfig"] {
        crate::rootfs::give_to_root(&linux_path_in_rootfs(&config.rootfs, cache));
    }
    let published = crate::desktop::sync(config, false);
    fs::sync();
    published
}

fn incomplete(config: &LxeConfig) -> bool {
    unfinished(|path| file_size(&linux_path_in_rootfs(&config.rootfs, path)) != 0)
}

/// Call before a program starts. An installation that stopped at its last steps
/// leaves programs that end at once. Makes up for these steps without a
/// question, once for each version of anyOS, and never waits for others. Leaves
/// LaTeX to the next installation, that can take minutes.
pub(super) fn make_up_for_install(config: &LxeConfig) {
    if !incomplete(config) || !Action::LinuxPackages.allowed() {
        return;
    }
    let config = LxeConfig::load();
    let note = format!("{}/finish-tried", config.db);
    let version = option_env!("ANYOS_VERSION").unwrap_or("");
    let needed = || incomplete(&config) && !fs::read_to_string(&note).is_ok_and(|tried| tried == version);
    let lock = || {
        let mut current = config.clone();
        // lxed names the folders in use. Leave others alone.
        daemon::try_install(&mut current).filter(|_| current.root == config.root && current.rootfs == config.rootfs)
    };
    let Some(_lease) = if_still_needed(needed, lock) else { return };
    if write_bytes_atomic(&note, version.as_bytes())
        && write_caches(&config, false)
        && publish(&config)
        && !incomplete(&config)
    {
        let _ = fs::unlink(&note);
    }
}
