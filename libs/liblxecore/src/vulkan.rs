//! Install a Vulkan runtime in the same Linux base used by all LXE apps.
//! Keep normal loader discovery. Lavapipe is a CPU fallback and must not
//! hide other installed ICDs or be presented as accelerated graphics.
use super::{
    apt_install, daemon, ensure_rootfs_layout, fs, gui, linux_path_in_rootfs, println,
    run_user_command, user_launcher_installed, LxeConfig, String,
};

const INFO: &str = "/usr/bin/vulkaninfo";
const CUBE: &str = "/usr/bin/vkcube";
const ICD: &str = "/usr/local/lib/libanyos_vk.so";
const MANIFEST: &str = "/usr/local/lib/anyos.json";

fn ready(config: &LxeConfig) -> bool {
    let installed =
        |path| crate::rootfs::file_size(&linux_path_in_rootfs(&config.rootfs, path)) > 0;
    let runtime = [
        INFO,
        CUBE,
        "/usr/bin/env",
        "/etc/ld.so.cache",
        "/usr/lib/x86_64-linux-gnu/libvulkan.so.1",
        "/usr/lib/x86_64-linux-gnu/libvulkan_lvp.so",
    ]
    .iter()
    .all(|path| installed(path));
    runtime
        && (installed("/usr/share/vulkan/icd.d/lvp_icd.x86_64.json")
            || installed("/usr/share/vulkan/icd.d/lvp_icd.json"))
}

fn prepare(config: &mut LxeConfig, verbose: bool) -> bool {
    let _lease = match daemon::acquire_write(config, "vulkan") {
        Ok(lease) => lease,
        Err(err) => {
            log_error!("lxe vulkan: {}", err);
            return false;
        }
    };
    ensure_rootfs_layout(config);
    let packages = [
        "base-files",
        "libc-bin",
        "coreutils",
        "libvulkan1",
        "mesa-vulkan-drivers",
        "vulkan-tools",
    ]
    .map(String::from);
    if !apt_install(config, &packages, true, verbose) || !ready(config) {
        log_error!("lxe vulkan: incomplete runtime. Run lxe vulkan --setup to retry.");
        return false;
    }
    fs::sync();
    true
}

pub(super) fn run(config: &mut LxeConfig, args: &[&str], verbose: bool) -> bool {
    let compute = args.first() == Some(&"--compute");
    if !(matches!(args, [] | ["--setup"] | ["--cube"] | ["--compute"])
        || matches!(args, ["--compute", program, ..] if program.starts_with('/')))
    {
        log_error!("Usage: lxe vulkan [--setup | --cube | --compute [/path/to/program args...]]");
        return false;
    }
    if compute
        && [ICD, MANIFEST]
            .iter()
            .any(|p| crate::rootfs::file_size(&linux_path_in_rootfs(&config.rootfs, p)) == 0)
    {
        log_error!("lxe vulkan: anyOS compute ICD missing. Build the image with Vulkan development headers.");
        return false;
    }
    if compute && libsyscall::gpu_compute_caps() & libsyscall::GPU_COMPUTE_GRID == 0 {
        log_error!("lxe vulkan: no verified anyOS compute device. Run gpuinfo to inspect the driver.");
        return false;
    }
    if !user_launcher_installed(config) {
        return false;
    }
    if args == ["--setup"] || !ready(config) {
        log_ok!("lxe vulkan: installing the Vulkan loader, Mesa drivers and tools.");
        if !prepare(config, verbose) {
            return false;
        }
    }
    if args == ["--setup"] {
        log_ok!("lxe vulkan: runtime installed");
        return true;
    }
    if compute {
        // Select the experimental ICD for this child only. A missing
        // compute device must never turn this test into a software run.
        let command = if args.len() == 1 {
            alloc::format!("{} --summary", INFO)
        } else {
            super::join_args(&args[1..])
        };
        println!("anyOS experimental Vulkan compute (one uint32 storage buffer)");
        return run_user_command(
            config,
            "vulkan",
            "/usr/bin/env",
            &alloc::format!("VK_DRIVER_FILES={} {}", MANIFEST, command),
        );
    }
    println!("A CPU device uses software rendering.");
    if args == ["--cube"] {
        gui(config, &["--user", CUBE])
    } else {
        run_user_command(config, "vulkan", INFO, "--summary")
    }
}
