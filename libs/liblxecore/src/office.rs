//! Debian desktop packages and user-mode LibreOffice startup.
use super::{
    apt_install, daemon, ensure_rootfs_layout, fs, gui_status, linux_path_in_rootfs, println,
    process, run_user_command, user_launcher_installed, LxeConfig, String,
};
use crate::rootfs::{copy_file, file_size, path_exists_no_follow};

const OFFICE: &str = "/usr/lib/libreoffice/program/soffice.bin";
const CONFIG: &str = "/etc/libreoffice/registry";
const DEFAULTS: &str = "/usr/lib/libreoffice/share/.registry";
const MODULES: &[&str] = &[
    "main",
    "writer",
    "calc",
    "draw",
    "impress",
    "Langpack-en-US",
    "res/fcfg_langpack_en-US",
];

pub(super) fn ready(config: &LxeConfig) -> bool {
    let installed = |s: &str| file_size(&linux_path_in_rootfs(&config.rootfs, s)) != 0;
    [
        OFFICE,
        "/usr/bin/env",
        "/etc/ld.so.cache",
        "/usr/lib/libreoffice/program/libvclplug_genlo.so",
        "/usr/lib/libreoffice/program/libmergedlo.so",
    ]
    .iter()
    .all(|s| installed(s))
        && MODULES
            .iter()
            .all(|name| installed(&alloc::format!("{CONFIG}/{name}.xcd")))
}

// Debian normally uses ucf in postinst. LXE extracts archives directly, and
// LibreOffice aborts at startup without these files. Runs after every package
// installation. Populate missing defaults only and keep the administrator's
// changes.
pub(super) fn configure(config: &LxeConfig) -> bool {
    for sub in ["", "/res"] {
        let src = linux_path_in_rootfs(&config.rootfs, &alloc::format!("{DEFAULTS}{sub}"));
        let dst = linux_path_in_rootfs(&config.rootfs, &alloc::format!("{CONFIG}{sub}"));
        let Ok(entries) = fs::read_dir(&src) else {
            continue; // Not installed. ready() checks the required modules.
        };
        for entry in entries {
            if !entry.name.ends_with(".xcd") || entry.name.contains('/') {
                continue;
            }
            let target = alloc::format!("{dst}/{}", entry.name);
            if !path_exists_no_follow(&target)
                && !copy_file(&alloc::format!("{src}/{}", entry.name), &target)
            {
                log_error!("lxe libreoffice: cannot install {}", entry.name);
                return false;
            }
        }
    }
    true
}

fn prepare(config: &mut LxeConfig, verbose: bool) -> bool {
    let _lease = match daemon::acquire_write(config, "libreoffice") {
        Ok(lease) => lease,
        Err(err) => {
            log_error!("lxe libreoffice: {}", err);
            return false;
        }
    };
    ensure_rootfs_layout(config);
    let packages = [
        "base-files",
        "libc-bin",
        "coreutils",
        "dash",
        "bash",
        "libreoffice-core",
        "libreoffice-writer",
        "libreoffice-calc",
        "libreoffice-impress",
        "libreoffice-style-colibre",
        "fonts-dejavu-core",
        "fonts-liberation",
        "fontconfig",
    ]
    .map(String::from);
    if !apt_install(config, &packages, true, verbose) {
        return false;
    }
    fs::sync();
    ready(config)
}

pub(super) fn run(config: &mut LxeConfig, args: &[&str], verbose: bool) -> bool {
    let option = match args {
        [] => "--writer",
        [arg @ ("--setup" | "--version" | "--writer" | "--calc" | "--draw" | "--impress")] => *arg,
        [path] if path.starts_with('/') && !path.starts_with("//") => *path,
        _ => {
            log_error!("Usage: lxe libreoffice [--setup | --version | --writer | --calc | --draw | --impress | /document]");
            return false;
        }
    };
    if !user_launcher_installed(config) {
        return false;
    }
    if option == "--setup" || !ready(config) {
        log_ok!("lxe libreoffice: preparing Debian packages and configuration");
        if !prepare(config, verbose) {
            log_error!("lxe libreoffice: incomplete setup. Retry with lxe libreoffice --setup.");
            return false;
        }
    }
    if option == "--setup" {
        log_ok!("lxe libreoffice: ready");
        return true;
    }
    // LXE uses a private home even when there is no passwd record for
    // this UID. Otherwise the UNO bootstrap can resolve the profile to /.
    let profile = alloc::format!(
        "-env:UserInstallation=file:///home/lxe-{}/.config/libreoffice/4",
        process::getuid()
    );
    if option == "--version" {
        return run_user_command(
            config,
            "libreoffice",
            OFFICE,
            &alloc::format!("{profile} {option}"),
        );
    }
    let args = [
        "--user",
        OFFICE,
        &profile,
        "--nologo",
        "--norestore",
        option,
    ];
    // soffice.bin requests one restart after provisioning a new profile.
    let mut code = gui_status(config, &args);
    if code == Some(81) {
        code = gui_status(config, &args);
    }
    if code != Some(0) {
        log_error!("lxe libreoffice: launch failed ({:?})", code);
        return false;
    }
    true
}
