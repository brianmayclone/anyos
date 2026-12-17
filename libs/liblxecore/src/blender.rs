//! Install Debian Blender once and run it with the user's private Linux home.
use super::{
    apt_install, daemon, ensure_rootfs_layout, fs, gui, join_args, linux_path_in_rootfs, println,
    run_user_command, user_launcher_installed, LxeConfig, String,
};
use crate::rootfs::{file_size, repair_tool_links};

const BLENDER: &str = "/usr/bin/blender";

fn ready(config: &LxeConfig) -> bool {
    [
        BLENDER,
        "/usr/bin/env",
        "/etc/ld.so.cache",
        "/usr/share/blender/scripts/modules/bpy/__init__.py",
        "/usr/lib/python3/dist-packages/numpy/__init__.py",
        "/usr/lib/x86_64-linux-gnu/dri/swrast_dri.so",
        "/usr/lib/x86_64-linux-gnu/libGLX_mesa.so.0",
    ]
    .iter()
    .all(|path| file_size(&linux_path_in_rootfs(&config.rootfs, path)) != 0)
}

fn prepare(config: &mut LxeConfig, verbose: bool) -> bool {
    let _lease = match daemon::acquire_write(config, "blender") {
        Ok(lease) => lease,
        Err(err) => {
            log_error!("lxe blender: {}", err);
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
        "blender",
        "blender-data",
        "python3",
        "python3-numpy",
        "libgl1-mesa-dri",
        "libglx-mesa0",
        "fontconfig",
        "fonts-dejavu-core",
    ]
    .map(String::from);
    if !apt_install(config, &packages, true, verbose) {
        return false;
    }
    repair_tool_links(&config.rootfs);
    fs::sync();
    ready(config)
}

pub(super) fn run(config: &mut LxeConfig, args: &[&str], verbose: bool) -> bool {
    let setup = args == ["--setup"];
    if !setup && args.first() == Some(&"--setup") {
        log_error!("Usage: lxe blender --setup");
        return false;
    }
    let virgl = args.first() == Some(&"--virgl");
    let args = args.strip_prefix(&["--virgl"]).unwrap_or(args);
    // Keep Blender's option order intact. Everything after -- belongs to
    // the script, including any apparent background-mode switches.
    let background = args.iter().take_while(|&&arg| arg != "--").any(|&arg| {
        matches!(
            arg,
            "--background" | "-b" | "--version" | "-v" | "--help" | "-h"
        )
    });
    if virgl && background {
        log_error!("lxe blender: --virgl requires a graphical launch");
        return false;
    }
    if !user_launcher_installed(config) {
        return false;
    }
    if setup || !ready(config) {
        log_ok!("lxe blender: preparing Debian packages");
        if !prepare(config, verbose) {
            log_error!("lxe blender: incomplete setup. Retry with lxe blender --setup.");
            return false;
        }
    }
    if setup {
        log_ok!("lxe blender: ready");
        return true;
    }
    if background {
        let options = join_args(args);
        if BLENDER.len() + 1 + options.len() > 255 {
            log_error!("lxe blender: argument list too long");
            return false;
        }
        return run_user_command(config, "blender", BLENDER, &options);
    }
    let mut command = alloc::vec![];
    if virgl {
        command.push("--virgl");
    }
    command.extend_from_slice(&["--user", BLENDER]);
    command.extend_from_slice(args);
    gui(config, &command)
}
