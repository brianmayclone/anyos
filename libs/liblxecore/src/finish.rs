//! What the scripts of Debian's packages would set up after an installation.
use super::{office, run_ldconfig, run_linux_process};
use crate::{config::LxeConfig, rootfs::{linux_path_in_rootfs, path_exists}};
use anyos_std::fs;

// LXE extracts archives without running Debian maintainer scripts. Do the
// toolkit setup once under the same write lease, regardless of the frontend.
pub(super) fn finish_install(config: &LxeConfig, changed: bool) -> bool {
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
    for (tool, args, cache) in [
        (
            "/usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0/gdk-pixbuf-query-loaders",
            "--update-cache",
            "/usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0/2.10.0/loaders.cache",
        ),
        (
            "/usr/bin/glib-compile-schemas",
            "/usr/share/glib-2.0/schemas",
            "/usr/share/glib-2.0/schemas/gschemas.compiled",
        ),
        (
            "/usr/bin/update-mime-database",
            "/usr/share/mime",
            "/usr/share/mime/mime.cache",
        ),
        (
            "/usr/bin/fc-cache",
            "",
            "/var/cache/fontconfig/CACHEDIR.TAG",
        ),
    ] {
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
    if let Err(tool) = crate::tex::configure(config, |path, args| run_linux_process(config, "lxe apt", path, args) == Some(0)) {
        log_warn!("lxe apt: {} failed, LaTeX may not work", tool);
    }
    // These tools ran with the account that installs. The files are for all.
    for cache in ["/etc/ld.so.cache", "/usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0/2.10.0/loaders.cache",
        "/usr/share/glib-2.0/schemas/gschemas.compiled", "/usr/share/mime", "/var/cache/fontconfig"] {
        crate::rootfs::give_to_root(&linux_path_in_rootfs(&config.rootfs, cache));
    }
    let published = crate::desktop::sync(config, false);
    fs::sync();
    published
}
