use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::{authorization::Action, fs, print, println, process};

use crate::config::LxeConfig;
use crate::daemon;
use crate::model::PackageInfo;
use crate::package::{
    format_bytes, install_deb, install_package, install_resolved_plan, package_installed,
    prefetch_install_plan, prepare_bootstrap_plan, resolve_install_plan, sync_dpkg_status, InstallProgress,
};
use crate::readiness::{shell_availability, LxeShellAvailability};
use crate::rootfs::{
    ensure_rootfs_layout, find_linux_bash, find_linux_shell, linux_path_in_rootfs, path_exists,
    path_exists_no_follow,
    print_path_probe, repair_rootfs_runtime, write_bytes_atomic,
};

const USER_LAUNCHER: &str = "/usr/local/bin/lxe-user";
const GIMP: &str = "/usr/bin/gimp-2.10";
const CHROME: &str = "/opt/google/chrome/chrome";

macro_rules! log_ok {
    ($($arg:tt)*) => {
        println!("[OK]\t{}", alloc::format!($($arg)*))
    };
}

// Warnings and errors go to the error output, so that a pipe gets only what
// the program prints.
macro_rules! log_warn {
    ($($arg:tt)*) => {
        anyos_std::eprintln!("[WARN]\t{}", alloc::format!($($arg)*))
    };
}

macro_rules! log_error {
    ($($arg:tt)*) => {
        anyos_std::eprintln!("[ERROR]\t{}", alloc::format!($($arg)*))
    };
}

macro_rules! log_fatal {
    ($($arg:tt)*) => {
        anyos_std::eprintln!("[FATAL]\t{}", alloc::format!($($arg)*))
    };
}

#[path = "package_remove.rs"]
mod package_remove;
#[path = "vendor_install.rs"]
mod vendor_install;
#[path = "toolchain_install.rs"]
mod toolchain_install;
#[path = "blender.rs"]
mod blender;
#[path = "office.rs"]
mod office;
#[path = "vulkan.rs"]
mod vulkan;

pub fn run_cli(raw: &str) {
    let mut verbose = false;
    // Only consume LXE options before the command. In particular,
    // `lxe run /usr/bin/gcc -v` must pass -v to the Linux process.
    let mut with_setup = false;
    let mut args = raw.split_ascii_whitespace().peekable();
    while let Some(&option) = args.peek() {
        match option {
            "--verbose" | "-v" => verbose = true,
            "--progress" => crate::package::REPORT_PROGRESS.store(true, core::sync::atomic::Ordering::Relaxed),
            "--with-setup" => with_setup = true,
            _ => break,
        }
        args.next();
    }
    let argv: Vec<&str> = args.collect();
    daemon::set_subject(crate::subject::of(&argv));
    let mut config = match argv.first().copied() {
        Some("run" | "gui" | "desktop-run" | "chrome") => LxeConfig::launch_paths(),
        _ => LxeConfig::load(),
    };

    // Setting up and the command share one approval. The kernel binds it to
    // this thread, so both have to happen in this process. It ends with it.
    let _approval = with_setup.then(|| {
        let approval = daemon::approve(Action::LinuxSetup).unwrap_or_else(|error| {
            log_fatal!("lxe setup: {}", error);
            process::exit(1);
        });
        if !init(&mut config, false, verbose) {
            drop(approval);
            process::exit(1);
        }
        config = LxeConfig::load();
        if crate::package::REPORT_PROGRESS.load(core::sync::atomic::Ordering::Relaxed) {
            println!("LXE-PROGRESS next 0 0");
        }
        approval
    });

    match argv.first().copied() {
        None | Some("help") | Some("--help") | Some("-h") => usage(),
        Some("status") => status(&config),
        Some("init" | "setup") => {
            if !init(&mut config, argv[0] == "init", verbose) {
                process::exit(1);
            }
        }
        Some("repair") => repair(&mut config),
        Some("apps") => {
            let Ok(lease) = daemon::acquire_write(&mut config, "apps") else {
                log_error!("lxe apps: Linux base busy");
                process::exit(1);
            };
            let success = crate::desktop::sync(&config, true);
            fs::sync();
            lease.release();
            if !success {
                process::exit(1);
            }
            log_ok!("Applications refreshed");
        }
        Some("toolchain") => {
            if let Err(message) = toolchain_install::command(&mut config, &argv[1..], verbose) {
                log_error!("lxe toolchain: {}", message);
                process::exit(1);
            }
        }
        Some("desktop-install") => {
            if let Err(message) = vendor_install::install(&mut config, &argv[1..], verbose) {
                log_error!("lxe desktop-install: {}", message);
                process::exit(1);
            }
        }
        Some("desktop-remove") => {
            if let Err(message) = vendor_install::remove(&mut config, &argv[1..]) {
                log_error!("lxe desktop-remove: {}", message);
                process::exit(1);
            }
        }
        Some("desktop-run") => {
            let Some(entry) = argv
                .get(1)
                .and_then(|id| crate::desktop::lookup(&config, id))
            else {
                log_error!("lxe: missing or unsupported desktop entry");
                process::exit(1);
            };
            if let Some(address) = argv.get(2) {
                process::exit(crate::desktop::addresses::open(&mut config, &entry, address));
            }
            if entry.terminal {
                let command = alloc::format!("Terminal --run lxe run --user {}", entry.argv.join(" "));
                if process::launch_app("/Applications/Terminal.app", &command) == u32::MAX {
                    log_error!("lxe: could not open Terminal");
                    process::exit(1);
                }
                return;
            }
            let mut command = alloc::vec!["--user"];
            command.extend(entry.argv.iter().map(String::as_str));
            if !gui(&config, &command) {
                process::exit(1);
            }
        }
        Some("run") => {
            let status = run(&mut config, &argv[1..]).unwrap_or(1);
            if status != 0 {
                process::exit(status);
            }
        }
        Some("gui") => {
            if !gui(&config, &argv[1..]) {
                process::exit(1);
            }
        }
        Some("blender") => {
            if !blender::run(&mut config, &argv[1..], verbose) {
                process::exit(1);
            }
        }
        Some("libreoffice") => {
            if !office::run(&mut config, &argv[1..], verbose) {
                process::exit(1);
            }
        }
        Some("vulkan") => {
            if !vulkan::run(&mut config, &argv[1..], verbose) {
                process::exit(1);
            }
        }
        Some("geekbench") => {
            if !geekbench(&mut config, &argv[1..], verbose) {
                process::exit(1);
            }
        }
        Some("gimp") => {
            if !gimp(&mut config, &argv[1..], verbose) {
                process::exit(1);
            }
        }
        Some("chrome") => chrome(&config, &argv[1..]),
        Some("shell") => shell(&mut config, &argv[1..]),
        Some("pkg") => {
            // One whole path, spaces included
            let path = raw.split_once(" install ").map(|(_, path)| path.trim().trim_matches('"'));
            pkg(&mut config, argv.get(1).copied(), path.filter(|path| !path.is_empty()), verbose)
        }
        Some(path) if path.starts_with('/') => {
            // A file that the user opens. The path is everything that is left.
            let child = process::spawn("/System/bin/lxeopen", &alloc::format!("lxeopen {}", raw.trim_start()));
            if child == u32::MAX {
                log_error!("lxe: cannot open the file");
                process::exit(1);
            }
            process::exit(process::waitpid(child));
        }
        Some("snap") => {
            if let Err(message) = inspect_snap(&argv[1..]) {
                log_error!("lxe snap: {}", message);
                process::exit(1);
            }
        }
        Some("apt") => apt(&mut config, &argv[1..], verbose),
        Some("ldconfig") => ldconfig(&mut config),
        Some(cmd) => {
            log_error!("lxe: unknown command '{}'", cmd);
            usage();
        }
    }
}

fn usage() {
    println!("lxe - Linux Experience Extension");
    println!();
    println!("Usage:");
    println!("  lxe [--verbose] status");
    println!("  lxe [--verbose] setup    (unattended Debian installation)");
    println!("  lxe [--verbose] init    (also configure the Linux root password)");
    println!("  lxe [--verbose] repair");
    println!("  lxe desktop-install <claude-desktop | claude-code | chatgpt | code | slack-desktop | teams-web> [verified.deb]");
    println!("  lxe desktop-remove <claude-desktop | claude-code | chatgpt | code | slack-desktop>");
    println!("  lxe apps                    (refresh Finder applications)");
    println!("  lxe gui <program> [args...] (start an installed program as user)");
    println!("  lxe [--verbose] run [--local-only] [--user] <linux-elf> [args...]");
    println!("  lxe gui [--user] [--indirect | --software] <absolute-linux-path> [args...]");
    println!("  lxe gui [--user] --virgl <absolute-linux-path> [args...]");
    println!("      --user runs as a non-root Linux user with a separate home");
    println!("      --indirect requests driver-backed legacy GLX for compatible Mesa clients");
    println!("      --virgl requests experimental Mesa virpipe on VirGL");
    println!("  lxe blender [--setup | --version | --background | --virgl] [Blender arguments]");
    println!("  lxe libreoffice [--setup | --version | --writer | --calc | --draw | --impress | /document]");
    println!("  lxe vulkan [--setup | --cube | --compute [/program args...]]");
    println!("  lxe geekbench [--sysinfo | --help | --cpu | --gpu-list | --gpu [Vulkan|OpenCL|CUDA]]    (Geekbench 7 in /opt/geekbench)");
    println!("  lxe gimp [--setup | --version | /path/to/image]    (auto-install on first use)");
    println!("  lxe chrome [--virgl] [<absolute-linux-file> | file:///path/to/file]");
    println!("  lxe [--verbose] shell [bash-args...]");
    println!("  lxe [--verbose] pkg install <file.deb>");
    println!("  lxe snap info <file.snap>  (read an unverified local manifest)");
    println!("  lxe snap ls <file.snap> [directory]  (list without following links)");
    println!("  lxe [--verbose] apt install <package> [package...]");
    println!("  lxe apt plan <package> [package...]");
    println!("  lxe toolchain <plan | install> <rust | node | coverage | dotnet | web | go | java | gradle | android>");
    println!("  lxe [--verbose] ldconfig    (regenerate /etc/ld.so.cache)");
}

/// Inspect the installed-format metadata without starting a Linux process,
/// unpacking the archive or treating its contents as a trusted Store assertion.
fn inspect_snap(args: &[&str]) -> Result<(), &'static str> {
    use libzip_client::squashfs::{self, Kind};
    let (path, directory) = match args {
        ["info", path] => (path, None),
        ["ls", path] => (path, Some("")),
        ["ls", path, directory] => (path, Some(*directory)),
        ["install" | "run", ..] => return Err(
            "Snap installation and execution are unavailable in LXE. Use info or ls for read-only inspection."
        ),
        _ => return Err("usage: lxe snap info <file.snap> | lxe snap ls <file.snap> [directory]"),
    };
    if !libzip_client::init() {
        return Err("could not load libzip");
    }
    let file = fs::File::open(path).map_err(|_| "could not open package")?;
    let fd = file.fd();
    let size = fs::lseek64(fd, 0, fs::SEEK_END).ok_or("could not determine package size")?;
    let read = |pos: u64, buf: &mut [u8]| {
        if fs::lseek64(fd, pos as i64, fs::SEEK_SET) != Some(pos) {
            return false;
        }
        let mut done = 0;
        while done < buf.len() {
            let count = fs::read(fd, &mut buf[done..]) as usize;
            if count == 0 || count > buf.len() - done {
                return false;
            }
            done += count;
        }
        true
    };
    if let Some(directory) = directory {
        let entries = squashfs::read_dir(read, size, directory, 4096)?;
        println!("Local SquashFS directory (unverified, read only)");
        for entry in entries {
            let kind = match entry.kind {
                Kind::Directory => "dir",
                Kind::File => "file",
                Kind::Link => "link",
                Kind::Special => "special",
            };
            // Preserve arbitrary Unix bytes, including terminal escapes,
            // without treating them as control sequences or new lines.
            let name: String = entry.name.iter().flat_map(|&b| core::ascii::escape_default(b))
                .map(char::from).collect();
            println!("  {}  {}", kind, name);
        }
        return Ok(());
    }
    let data = squashfs::read_file(read, size, "meta/snap.yaml", 256 * 1024)?;
    let text = core::str::from_utf8(&data).map_err(|_| "manifest is not UTF-8")?;
    if text.trim().is_empty() || text.chars().any(|ch| {
        (ch.is_control() && !matches!(ch, '\n' | '\t')) ||
            matches!(ch, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    }) {
        return Err("empty manifest or unsafe terminal characters");
    }
    println!("Local meta/snap.yaml (unverified, read only)");
    for line in text.lines() {
        println!("  {}", line);
    }
    Ok(())
}

fn user_launcher_installed(config: &LxeConfig) -> bool {
    if !path_exists(&linux_path_in_rootfs(&config.rootfs, USER_LAUNCHER)) {
        log_error!("lxe --user: missing {} in the Linux base", USER_LAUNCHER);
        return false;
    }
    true
}

pub(crate) fn gui(config: &LxeConfig, args: &[&str]) -> bool {
    match gui_status(config, args) {
        Some(0) => true,
        Some(code) => {
            log_error!("lxe gui: application exited with {}", code);
            false
        }
        None => false,
    }
}

fn gui_status(config: &LxeConfig, mut args: &[&str]) -> Option<u32> {
    let mut user = false;
    let mut mode = "";
    while let Some((option, rest)) = args.split_first() {
        match *option {
            "--user" if !user => user = true,
            "--indirect" | "--virgl" | "--software" if mode.is_empty() => mode = option,
            _ => break,
        }
        args = rest;
    }
    let (path, rest) = args.split_first()?;
    let resolved;
    let path = if path.starts_with('/') {
        *path
    } else {
        let Some(program) = crate::desktop::executable(&config.rootfs, path) else {
            log_error!("lxe gui: program not found: {}", path);
            return None;
        };
        resolved = program;
        user = true;
        &resolved
    };
    let mut command = String::from("lxegui ");
    if !mode.is_empty() {
        command.push_str(mode);
        command.push(' ');
    }
    if user {
        if !user_launcher_installed(config) {
            return None;
        }
        command.push_str(USER_LAUNCHER);
        command.push(' ');
    }
    command.push_str(path);
    for arg in rest {
        command.push(' ');
        command.push_str(arg);
    }
    // lxegui independently checks the expanded /usr/bin/env command.
    if command.len() >= process::ARGS_MAX {
        log_error!("lxe gui: argument list too long");
        return None;
    }
    let child = process::spawn("/System/bin/lxegui", &command);
    if child == u32::MAX {
        log_error!("lxe gui: application failed");
        return None;
    }
    Some(process::waitpid(child))
}

fn prepare_gimp(config: &mut LxeConfig, verbose: bool) -> bool {
    let lease = match daemon::acquire_write(config, "gimp") {
        Ok(lease) => lease,
        Err(err) => {
            log_error!("lxe gimp: {}", err);
            return false;
        }
    };
    ensure_rootfs_layout(config);
    let packages = ["gimp", "iso-codes", "libasound2"].map(String::from);
    if !apt_install(config, &packages, true, verbose) {
        log_error!("lxe gimp: installation incomplete. Run lxe gimp again to resume.");
        return false;
    }
    fs::sync();
    lease.release();
    true
}

fn gimp(config: &mut LxeConfig, args: &[&str], verbose: bool) -> bool {
    let image = match args {
        [] | ["--setup"] | ["--version"] => None,
        [file] if file.starts_with('/') && !file.starts_with("//") => Some(*file),
        _ => {
            log_error!("Usage: lxe gimp [--setup | --version | /path/to/image]");
            return false;
        }
    };
    if !user_launcher_installed(config) {
        return false;
    }
    let ready = |cfg: &LxeConfig| {
        [
            GIMP,
            "/usr/bin/env",
            "/etc/ld.so.cache",
            "/usr/share/mime/mime.cache",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/gimp/2.0/themes/Dark/gtkrc",
            "/usr/share/iso-codes/json/iso_639-2.json",
            "/usr/lib/gimp/2.0/plug-ins/file-pnm/file-pnm",
            "/usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0/2.10.0/loaders.cache",
            "/usr/lib/x86_64-linux-gnu/gtk-2.0/2.10.0/engines/libpixmap.so",
        ]
        .iter()
        .all(|p| crate::rootfs::file_size(&linux_path_in_rootfs(&cfg.rootfs, p)) != 0)
    };
    if args == ["--setup"] || !ready(config) {
        log_ok!("lxe gimp: preparing Debian and GIMP. First use requires network access.");
        if !prepare_gimp(config, verbose) || !ready(config) {
            log_error!("lxe gimp: missing runtime files or desktop caches");
            return false;
        }
    }
    if args == ["--setup"] {
        log_ok!("lxe gimp: ready");
        return true;
    }
    if args == ["--version"] {
        return run_user_command(config, "gimp", GIMP, "--version");
    }
    // Each LXE application owns a private X display. Skip the splash window.
    let mut command = alloc::vec!["--user", GIMP, "--new-instance", "--no-splash"];
    if let Some(path) = image {
        command.push(path);
    }
    gui(config, &command)
}

fn run_user_command(config: &mut LxeConfig, name: &str, program: &str, option: &str) -> bool {
    let _lease = match daemon::acquire_run(config, name) {
        Ok(lease) => lease,
        Err(err) => {
            log_error!("lxe {}: {}", name, err);
            return false;
        }
    };
    let path = linux_path_in_rootfs(&config.rootfs, USER_LAUNCHER);
    let args = alloc::format!("{} {}", program, option);
    run_linux_process(config, name, &path, &args) == Some(0)
}

fn geekbench(config: &mut LxeConfig, args: &[&str], verbose: bool) -> bool {
    let option = match args {
        [] | ["--sysinfo"] => "--sysinfo",
        ["--cpu"] => "--cpu",
        ["--gpu-list"] => "--gpu-list",
        ["--gpu"] => "--gpu Vulkan",
        ["--gpu", api] if api.eq_ignore_ascii_case("vulkan") => "--gpu Vulkan",
        ["--gpu", api] if api.eq_ignore_ascii_case("opencl") => "--gpu OpenCL",
        ["--gpu", api] if api.eq_ignore_ascii_case("cuda") => "--gpu CUDA",
        ["--help"] => "--help",
        _ => {
            log_error!("Usage: lxe geekbench [--sysinfo | --help | --cpu | --gpu-list | --gpu [Vulkan|OpenCL|CUDA]]");
            return false;
        }
    };
    if !user_launcher_installed(config) {
        return false;
    }
    let program = "/opt/geekbench/geekbench7";
    for file in [
        program,
        "/opt/geekbench/geekbench_x86_64",
        "/opt/geekbench/geekbench-workload.plxr",
    ] {
        if crate::rootfs::file_size(&linux_path_in_rootfs(&config.rootfs, file)) == 0 {
            log_error!(
                "lxe geekbench: missing {}. Extract the Linux x64 package into {}/opt/geekbench.",
                file,
                config.rootfs
            );
            return false;
        }
    }
    let installed =
        |path| crate::rootfs::file_size(&linux_path_in_rootfs(&config.rootfs, path)) > 0;
    // Debian archives can use either layout, depending on usrmerge.
    let libgcc = installed("/lib/x86_64-linux-gnu/libgcc_s.so.1")
        || installed("/usr/lib/x86_64-linux-gnu/libgcc_s.so.1");
    if !installed("/etc/ld.so.cache") || !installed("/usr/bin/env") || !libgcc
    {
        let _lease = match daemon::acquire_write(config, "geekbench") {
            Ok(lease) => lease,
            Err(err) => {
                log_error!("lxe geekbench: {}", err);
                return false;
            }
        };
        ensure_rootfs_layout(config);
        let deps = ["base-files", "libc-bin", "libgcc-s1", "bash", "coreutils"].map(String::from);
        if !apt_install(config, &deps, true, verbose) {
            return false;
        }
        fs::sync();
    }
    if option == "--gpu Vulkan"
        && !path_exists(&linux_path_in_rootfs(
            &config.rootfs,
            "/usr/lib/x86_64-linux-gnu/libvulkan.so.1",
        ))
    {
        log_error!(
            "lxe geekbench: run lxe vulkan first to install Vulkan and check the device type."
        );
        return false;
    }
    if option == "--cpu" || option.starts_with("--gpu ") {
        log_warn!("Geekbench Free uploads benchmark results to Geekbench Browser when online.");
    } else if args.is_empty() {
        println!("Use --cpu to benchmark or --gpu-list to check devices. Geekbench Free uploads results when online.");
    }
    run_user_command(config, "geekbench", program, option)
}

fn chrome(config: &LxeConfig, args: &[&str]) {
    let virgl = args.first() == Some(&"--virgl");
    let url = match &args[virgl as usize..] {
        [] => String::from("about:blank"),
        [file] if file.starts_with('/') && !file.starts_with("//") => alloc::format!("file://{}", file),
        [url] if url.starts_with("file:///") && !url.starts_with("file:////") => String::from(*url),
        _ => {
            log_error!("lxe chrome: expected one absolute Linux file path or file:/// URL");
            return;
        }
    };
    if !path_exists(&linux_path_in_rootfs(&config.rootfs, CHROME)) {
        log_error!("lxe chrome: install the Google Chrome amd64 .deb with lxe pkg install first");
        return;
    }
    let command = [
        "--virgl", "--user", CHROME, "--no-first-run", "--no-default-browser-check",
        "--disable-background-networking", "--ozone-platform=x11", &url,
    ];
    gui(config, &command[(!virgl) as usize..]);
}

fn status(config: &LxeConfig) {
    println!("lxe status");
    println!("  abi: linux-x86_64 tier-0");
    println!("  root: {}", config.root);
    println!("  linux-base: {}", config.rootfs);
    println!("  installation: {}", crate::readiness::installation().name());
    println!(
        "  apt-source: {}/dists/{}/{}/binary-{}/Packages.gz",
        config.apt_base, config.apt_dist, config.apt_component, config.apt_arch
    );
    println!("  config: confd system/services/lxe");
    println!("  supported-package-data: data.tar.gz, data.tar.xz");
    match daemon::status() {
        Ok(status) => {
            println!("  lxed: ready");
            println!("  lxed-root: {}", status.root);
            println!("  lxed-rootfs: {}", status.rootfs);
            println!("  lxed-active-runs: {}", status.active_runs);
            println!("  lxed-active-processes: {}", status.active_processes);
            println!("  lxed-writer: {}", status.writer);
            println!("  lxed-syncs: {}", status.syncs);
        }
        Err(err) => println!("  lxed: unavailable ({})", err),
    }
}

pub(crate) fn run(config: &mut LxeConfig, mut args: &[&str]) -> Option<u32> {
    if args.first() == Some(&"--local-only") {
        // Without the rule the program would be open to others.
        if !process::listen_only_locally() {
            log_error!("lxe run --local-only: this system cannot do that");
            return None;
        }
        args = &args[1..];
    }
    if args.is_empty() {
        log_error!("lxe run: missing Linux ELF path");
        return None;
    }

    let (program, params) = if args[0] == "--user" {
        if !args.get(1).is_some_and(|path| path.trim_start_matches('"').starts_with('/')) {
            log_error!("lxe run --user: expected an absolute Linux executable path");
            return None;
        }
        if !user_launcher_installed(config) {
            return None;
        }
        (USER_LAUNCHER, &args[1..])
    } else {
        (args[0], &args[1..])
    };
    let lease = match daemon::acquire_run(config, "run") {
        Ok(lease) => lease,
        Err(err) => {
            log_fatal!("lxe run: lxed unavailable: {}", err);
            return None;
        }
    };
    if !own_home(config) {
        lease.release();
        return None;
    }
    let mut path = resolve_run_path(&config.rootfs, program);
    let mut child_args = join_args(params);
    if let Some(script) = script_name(&config.rootfs, program, &path) {
        child_args = alloc::format!("{script} {child_args}");
        path = linux_path_in_rootfs(&config.rootfs, SCRIPT_LAUNCHER);
    }
    let status = run_linux_process(config, "lxe run", &path, &child_args);
    lease.release();
    status
}

/// The kernel starts only ELF files for native programs. For a script, env
/// makes the Linux call that reads its first line.
const SCRIPT_LAUNCHER: &str = "/usr/bin/env";

/// The Linux name of a script in the Linux folder. env would take a name with
/// "=" for a variable.
fn script_name(rootfs: &str, program: &str, path: &str) -> Option<String> {
    let name = path.strip_prefix(rootfs).filter(|name| name.starts_with('/'))?;
    if program.contains('=') || !crate::elf::is_script(path, rootfs) {
        return None;
    }
    Some(if program.starts_with(rootfs) || !program.starts_with('/') { name.into() } else { program.into() })
}

/// Programs run settings from their home folder. lxed has just prepared it.
fn own_home(config: &LxeConfig) -> bool {
    anyos_std::user_dirs::ensure(); // The home folder leads to them.
    let uid = process::getuid();
    let usable = crate::homes::usable(config, uid);
    if !usable {
        let name = if uid == 0 { "/root".into() } else { alloc::format!("/home/lxe-{uid}") };
        log_error!("The Linux home folder {name} is missing or other accounts can change it.");
        log_warn!("An administrator has to give it back to its account.");
    }
    usable
}

fn shell(config: &mut LxeConfig, args: &[&str]) {
    let pty_bridge = args.first().copied() == Some("--pty-bridge");
    if !pty_bridge {
        open_shell_app(config);
        return;
    }

    let args = &args[1..];
    let lease = match daemon::acquire_run(config, "shell") {
        Ok(lease) => lease,
        Err(err) => {
            log_fatal!("lxe shell: lxed unavailable: {}", err);
            return;
        }
    };
    if !own_home(config) {
        lease.release();
        return;
    }
    println!("LXE rootfs: {}", config.rootfs);
    println!("lxe shell: preparing runtime...");
    ensure_rootfs_layout(config);
    println!("lxe shell: syncing dpkg status...");
    sync_dpkg_status(config, &config.rootfs);
    let Some(path) = find_linux_bash(&config.rootfs) else {
        log_error!("lxe shell: bash not found");
        log_warn!("lxe shell: run 'lxe init' or install bash first");
        lease.release();
        return;
    };
    let child_args = if args.is_empty() {
        String::from("-i")
    } else {
        join_args(args)
    };
    println!("lxe shell: starting bash {}", child_args);
    println!();
    run_linux_process(config, "lxe shell", &path, &child_args);
    lease.release();
}

fn open_shell_app(config: &LxeConfig) {
    match shell_availability(config) {
        LxeShellAvailability::Ready { .. } => {}
        LxeShellAvailability::MissingRootfs { rootfs } => {
            log_error!("lxe shell: LXE is not installed at {}", rootfs);
            log_warn!("lxe shell: run 'lxe init' first");
            return;
        }
        LxeShellAvailability::MissingBash { rootfs } => {
            log_error!("lxe shell: bash is not installed in {}", rootfs);
            log_warn!("lxe shell: run 'lxe apt install bash' or re-run 'lxe init'");
            return;
        }
    }

    let tid = process::launch_app("/Applications/Management/LXE Shell.app/LXE Shell", "");
    if tid == u32::MAX {
        log_fatal!("lxe shell: failed to open LXE Shell.app");
        log_warn!("lxe shell: internal fallback for diagnostics: lxe shell --pty-bridge");
    }
}

fn init(config: &mut LxeConfig, configure_password: bool, verbose: bool) -> bool {
    let lease = match daemon::acquire_write(config, "init") {
        Ok(lease) => lease,
        Err(err) => {
            log_fatal!("lxe init: {}", err);
            return false;
        }
    };
    ensure_rootfs_layout(config);

    log_ok!("linux base ready at {}", config.rootfs);
    log_ok!("bootstrapping minimal Debian userland with apt");
    let bootstrapped = bootstrap_rootfs(config, &config.rootfs, verbose);
    fs::sync();
    if bootstrapped {
        crate::rootfs::repair_tool_links(&config.rootfs);
        // Generate /etc/ld.so.cache so every later Linux process starts fast
        // (one cache lookup per library instead of ~10 failed path probes).
        run_ldconfig(config);
        fs::sync();
    }
    if configure_password && !bootstrapped {
        log_warn!("lxe init: bootstrap incomplete; skipping root password setup");
    }
    let success = bootstrapped
        && (!configure_password || configure_root_password(config, &config.rootfs));
    lease.release();
    success
}

fn repair(config: &mut LxeConfig) {
    let lease = match daemon::acquire_write(config, "repair") {
        Ok(lease) => lease,
        Err(err) => {
            log_fatal!("lxe repair: {}", err);
            process::exit(1);
        }
    };
    ensure_rootfs_layout(config);
    repair_rootfs_runtime(&config.rootfs);
    if !crate::desktop::sync(config, true) {
        log_warn!("lxe repair: could not refresh all applications");
    }
    fs::sync();
    log_ok!("lxe repair: Linux base repaired at {}", config.rootfs);
    lease.release();
}

fn resolve_run_path(rootfs: &str, path: &str) -> String {
    if path.starts_with("/System/")
        || path.starts_with("/Applications/")
        || path.starts_with("/Users/")
    {
        String::from(path)
    } else {
        // The file can have a stored name, when another one has the same name
        // in other letters.
        let rel = crate::case_names::CaseNames::load(rootfs).place(path.trim_start_matches('/'), false, |rel| {
            path_exists_no_follow(&alloc::format!("{rootfs}/{rel}"))
        });
        linux_path_in_rootfs(rootfs, &rel)
    }
}

fn pkg(config: &mut LxeConfig, command: Option<&str>, path: Option<&str>, verbose: bool) {
    match command {
        Some("install") => {
            if let Some(path) = path {
                let lease = match daemon::acquire_write(config, "pkg") {
                    Ok(lease) => lease,
                    Err(err) => {
                        log_fatal!("lxe pkg: {}", err);
                        process::exit(1);
                    }
                };
                ensure_rootfs_layout(config);
                let result = install_file(config, path, verbose);
                lease.release();
                match result {
                    Ok(name) => log_ok!("lxe pkg: installed '{}'", name),
                    Err(reason) => {
                        log_error!("lxe pkg: {}", reason);
                        process::exit(1);
                    }
                }
            } else {
                log_error!("lxe pkg install: missing .deb path");
            }
        }
        _ => log_error!("lxe pkg: expected install <file.deb>"),
    }
}

/// Installs a package file with everything that it needs. The caller holds the
/// lease.
fn install_file(config: &mut LxeConfig, path: &str, verbose: bool) -> Result<String, &'static str> {
    let data = crate::package::read_file(path, usize::MAX).ok_or("cannot read the file")?;
    let info = crate::package::file_info(config, &data, path)?;
    let mut progress = InstallProgress::new(verbose, 1, "package");
    let Some(plan) = crate::package::resolve_file_plan(config, &info, &config.rootfs, &mut progress) else {
        progress.finish();
        return Err("something that the program needs is not available, check the network");
    };
    progress.finish();
    if !plan.is_empty() && !install_plan(config, &plan, &[], true, verbose) {
        return Err("something that the program needs could not be installed");
    }
    let mut progress = InstallProgress::new(verbose, 1, "package");
    progress.set_overall(0, 1);
    if !install_deb(config, data, path, &config.rootfs, Some(&info), &mut progress) {
        progress.finish();
        return Err("the package could not be installed");
    }
    // The user asked for this one, so it stays when others go.
    package_remove::note_install(config, &[], core::slice::from_ref(&info.package));
    if !finish_install(config, true) {
        log_warn!("lxe pkg: application setup incomplete");
    }
    progress.set_overall(1, 1);
    progress.finish();
    Ok(info.package)
}

fn apt(config: &mut LxeConfig, args: &[&str], verbose: bool) {
    // Parse subcommand, flags (-y/--yes/--assume-yes) and package names,
    // mirroring `apt-get install [-y] <pkg>...`.
    let mut assume_yes = false;
    let mut subcommand: Option<&str> = None;
    let mut packages: Vec<String> = Vec::new();
    for &arg in args {
        match arg {
            "-y" | "--yes" | "--assume-yes" => assume_yes = true,
            _ if arg.starts_with('-') => {} // tolerate other flags (-q, --no-install-recommends, ...)
            _ if subcommand.is_none() => subcommand = Some(arg),
            _ => packages.push(String::from(arg)),
        }
    }

    if subcommand == Some("plan") {
        apt_plan(config, &packages, verbose);
        return;
    }
    if subcommand == Some("remove") {
        if let Err(message) = package_remove::remove(config, &packages, assume_yes) {
            log_error!("lxe apt remove: {}", message);
            process::exit(1);
        }
        return;
    }
    if subcommand != Some("install") {
        log_error!("lxe apt: expected 'install', 'remove' or 'plan' and package names");
        return;
    }
    if packages.is_empty() {
        log_error!("lxe apt install: missing package name");
        return;
    }

    let lease = match daemon::acquire_write(config, "apt") {
        Ok(lease) => lease,
        Err(err) => {
            log_fatal!("lxe apt: {}", err);
            process::exit(1);
        }
    };
    ensure_rootfs_layout(config);
    let success = apt_install(config, &packages, assume_yes, verbose);
    lease.release();
    if !success {
        process::exit(1);
    }
}

/// Sizes for a frontend to show before it asks. This neither downloads nor
/// writes, so it needs no approval. Without a complete index or with an
/// unknown size the answer is "unknown", never a guess.
fn apt_plan(config: &LxeConfig, packages: &[String], verbose: bool) {
    let mut progress = InstallProgress::new(verbose, packages.len() as u32, "packages");
    let index = if packages.is_empty() { None } else { crate::apt_index::load(config) };
    let plan = index.and_then(|index| {
        crate::package::resolve_from_index(config, &index, packages, &config.rootfs, &mut progress)
    });
    let Some(plan) = plan else {
        println!("LXE-PLAN unknown");
        return;
    };
    let new: Vec<&PackageInfo> = plan
        .iter()
        .filter(|info| !package_installed(config, &info.package, &config.rootfs))
        .collect();
    let archives = crate::package::archive_plan(config, new.iter().copied(), &mut progress);
    if [&archives.download, &archives.cached, &archives.installed].iter().any(|e| e.incomplete) {
        println!("LXE-PLAN unknown");
        return;
    }
    println!(
        "LXE-PLAN {} {} {} {}",
        new.len(),
        archives.download.known,
        archives.cached.known,
        archives.installed.known
    );
}

/// `apt-get install`-style flow: resolve ONE combined dependency plan for all
/// requested packages + their dependencies up front, print an apt-style
/// summary, confirm (unless `--yes`), then download archives in parallel and
/// unpack/configure.
fn apt_install(
    config: &mut LxeConfig,
    packages: &[String],
    assume_yes: bool,
    verbose: bool,
) -> bool {
    let mut progress = InstallProgress::new(verbose, packages.len() as u32, "packages");

    let Some(plan) = resolve_install_plan(config, packages, &config.rootfs, &mut progress) else {
        println!("E: Unable to resolve the dependency plan.");
        return false;
    };

    install_plan(config, &plan, packages, assume_yes, verbose)
}

/// Without `packages` the plan is what a package from a file needs.
fn install_plan(
    config: &mut LxeConfig,
    plan: &[PackageInfo],
    packages: &[String],
    assume_yes: bool,
    verbose: bool,
) -> bool {
    let mut progress = InstallProgress::new(verbose, plan.len() as u32, "packages");
    let new_packages: Vec<&PackageInfo> = plan
        .iter()
        .filter(|info| !package_installed(config, &info.package, &config.rootfs))
        .collect();

    if new_packages.is_empty() {
        package_remove::note_install(config, &[], packages);
        for pkg in packages {
            println!("{} is already the newest version.", pkg);
        }
        println!("0 upgraded, 0 newly installed, 0 to remove and 0 not upgraded.");
        return finish_install(config, false);
    }

    print_install_list(&new_packages);
    let archives = crate::package::archive_plan(config, new_packages.iter().copied(), &mut progress);
    let describe = |estimate: &crate::model::Estimate| {
        if estimate.incomplete { String::from("unknown") } else { format_bytes(estimate.known) }
    };
    println!(
        "0 upgraded, {} newly installed, 0 to remove and 0 not upgraded.",
        new_packages.len()
    );
    println!("Download: {}. Cached archives: {}.",
        describe(&archives.download), describe(&archives.cached));
    println!("Estimated additional installed size: {}.", describe(&archives.installed));
    if !archives.check_space(config, &config.rootfs, &mut progress) {
        return false;
    }

    if !assume_yes && !confirm_continue() {
        println!("Abort.");
        return false;
    }

    package_remove::note_install(config, &new_packages, packages);
    if !prefetch_install_plan(config, &archives.missing, &mut progress) {
        if progress.space_error.is_some() {
            return false;
        }
        log_warn!("apt: parallel prefetch incomplete; falling back to on-demand downloads");
    }
    if !install_resolved_plan(config, plan, &config.rootfs, &mut progress) {
        println!("E: Sub-process returned an error code.");
        return false;
    }

    sync_dpkg_status(config, &config.rootfs);
    finish_install(config, true)
}

// LXE extracts archives without running Debian maintainer scripts. Do the
// toolkit setup once under the same write lease, regardless of the frontend.
fn finish_install(config: &LxeConfig, changed: bool) -> bool {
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
            let path = linux_path_in_rootfs(&config.rootfs, tool);
            if run_linux_process(config, "lxe apt", &path, args) != Some(0) {
                log_warn!("lxe apt: {} failed", tool);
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

/// Print the apt-style "The following NEW packages will be installed:" block,
/// wrapping package names at ~76 columns with a two-space indent.
fn print_install_list(packages: &[&PackageInfo]) {
    println!("The following NEW packages will be installed:");
    let mut line = String::new();
    for info in packages {
        if !line.is_empty() && line.len() + 1 + info.package.len() > 76 {
            println!("  {}", line);
            line = String::new();
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(&info.package);
    }
    if !line.is_empty() {
        println!("  {}", line);
    }
}

/// Prompt "Do you want to continue? [Y/n]" and read one line from stdin.
/// Returns true for yes/empty (apt's default), false for no and Ctrl+D.
fn confirm_continue() -> bool {
    print!("Do you want to continue? [Y/n] ");
    let mut buf = [0u8; 8];
    let n = fs::read(0, &mut buf);
    println!();
    if n == 0 && anyos_std::ipc::has_terminal() {
        return false; // Ctrl+D
    }
    if n == 0 || n == u32::MAX {
        return true; // non-interactive / no input → apt default is Yes
    }
    matches!(buf[0], b'\n' | b'\r' | b'y' | b'Y')
}

fn bootstrap_rootfs(config: &LxeConfig, rootfs: &str, verbose: bool) -> bool {
    let mut failed = Vec::new();
    let mut progress = InstallProgress::new(verbose, config.bootstrap_seed.len() as u32, "seeds");
    progress.set_overall(0, config.bootstrap_seed.len() as u32);
    write_bootstrap_state(config, rootfs, "running", &failed);

    let mut done = 0u32;
    let mut plan_installed = false;
    if let Some(plan) = prepare_bootstrap_plan(config, rootfs, &mut progress) {
        if install_resolved_plan(config, &plan, rootfs, &mut progress) {
            plan_installed = true;
            done = count_installed_bootstrap_packages(config, rootfs);
            progress.set_overall(done, config.bootstrap_seed.len() as u32);
            write_bootstrap_state(config, rootfs, "running", &failed);
        } else if progress.space_error.is_none() {
            log_warn!("lxe init: planned install incomplete; falling back to recursive installer");
        }
    } else if progress.space_error.is_none() {
        log_warn!("lxe init: could not build full download plan; falling back to serial resolver");
    }

    if progress.space_error.is_some() {
        write_bootstrap_state(config, rootfs, "incomplete", &failed);
        return false;
    }
    if !plan_installed {
        for pkg in &config.bootstrap_seed {
            if package_installed(config, pkg, rootfs) {
                done += 1;
                progress.set_overall(done, config.bootstrap_seed.len() as u32);
                write_bootstrap_state(config, rootfs, "running", &failed);
                continue;
            }
            log_ok!("lxe init: bootstrap installing missing seed '{}'", pkg);
            if install_package(config, pkg, rootfs, &mut progress) {
                done += 1;
            } else if progress.space_error.is_some() {
                failed.push(pkg.clone());
                write_bootstrap_state(config, rootfs, "incomplete", &failed);
                return false;
            } else {
                progress.finish();
                log_error!("lxe init: bootstrap seed '{}' failed", pkg);
                failed.push(pkg.clone());
            }
            progress.set_overall(done, config.bootstrap_seed.len() as u32);
            write_bootstrap_state(config, rootfs, "running", &failed);
        }
    }

    let mut ok = bootstrap_packages_complete(config, rootfs);
    if ok && !verify_bootstrap_integrity(rootfs) {
        ok = false;
    }
    write_bootstrap_state(
        config,
        rootfs,
        if ok { "complete" } else { "incomplete" },
        &failed,
    );
    if ok {
        progress.set_overall(
            config.bootstrap_seed.len() as u32,
            config.bootstrap_seed.len() as u32,
        );
        progress.finish();
        log_ok!("lxe init: bootstrap complete");
    } else {
        progress.finish();
        log_error!("lxe init: bootstrap incomplete; see diagnostics above");
    }
    ok
}

fn bootstrap_packages_complete(config: &LxeConfig, rootfs: &str) -> bool {
    for pkg in &config.bootstrap_seed {
        if !package_installed(config, pkg, rootfs) {
            return false;
        }
    }
    true
}

fn count_installed_bootstrap_packages(config: &LxeConfig, rootfs: &str) -> u32 {
    let mut installed = 0u32;
    for pkg in &config.bootstrap_seed {
        if package_installed(config, pkg, rootfs) {
            installed += 1;
        }
    }
    installed
}

fn write_bootstrap_state(
    config: &LxeConfig,
    rootfs: &str,
    status: &str,
    failed_this_run: &[String],
) {
    let mut body = String::new();
    body.push_str("Status: ");
    body.push_str(status);
    body.push('\n');
    body.push_str("RootFS: ");
    body.push_str(rootfs);
    body.push('\n');

    for pkg in &config.bootstrap_seed {
        if package_installed(config, pkg, rootfs) {
            body.push_str("Installed: ");
        } else {
            body.push_str("Missing: ");
        }
        body.push_str(pkg);
        body.push('\n');
    }

    for pkg in failed_this_run {
        if !package_installed(config, pkg, rootfs) {
            body.push_str("Failed: ");
            body.push_str(pkg);
            body.push('\n');
        }
    }

    let state_path = alloc::format!("{}/bootstrap-state", config.db);
    let _ = write_bytes_atomic(&state_path, body.as_bytes());
    fs::sync();
}

fn verify_bootstrap_integrity(rootfs: &str) -> bool {
    let mut ok = true;
    if find_linux_shell(rootfs).is_none() {
        log_error!("lxe init: bootstrap missing Linux shell (/bin/bash, /bin/dash or /bin/sh)");
        for linux_path in ["/bin/bash", "/usr/bin/bash", "/bin/dash", "/bin/sh"] {
            let path = linux_path_in_rootfs(rootfs, linux_path);
            print_path_probe("lxe init", &path);
        }
        ok = false;
    }
    if find_passwd_binary(rootfs).is_none() {
        log_error!("lxe init: bootstrap missing passwd binary");
        for linux_path in ["/usr/bin/passwd", "/bin/passwd"] {
            let path = linux_path_in_rootfs(rootfs, linux_path);
            print_path_probe("lxe init", &path);
        }
        ok = false;
    }
    ok
}

fn configure_root_password(config: &LxeConfig, rootfs: &str) -> bool {
    let Some(passwd) = find_passwd_binary(rootfs) else {
        log_warn!("lxe init: passwd binary not found; root password not configured");
        log_warn!("lxe init: try later after 'lxe apt install passwd'");
        return false;
    };

    if fs::isatty(0) != 1 || fs::isatty(1) != 1 {
        log_warn!("lxe init: root password setup needs an interactive terminal");
        log_warn!("lxe init: run later: lxe run {} root", passwd);
        return false;
    }

    log_ok!("lxe init: starting passwd for root");
    let code = run_linux_process(config, "lxe passwd", &passwd, "root");
    if code != Some(0) {
        return false;
    }
    log_ok!("lxe init: root password configured");
    true
}

fn find_passwd_binary(rootfs: &str) -> Option<String> {
    for linux_path in ["/usr/bin/passwd", "/bin/passwd"] {
        let path = linux_path_in_rootfs(rootfs, linux_path);
        if path_exists(&path) {
            return Some(path);
        }
    }
    None
}

/// Run `ldconfig` inside the lxe rootfs to (re)generate `/etc/ld.so.cache`.
///
/// Without the cache, the dynamic linker (`ld-linux`) probes ~10 search-path
/// candidates per shared library on every process start (each a failed
/// `open()` through the path-translation + VFS layer). With it, every library
/// resolves in a single cache lookup. This is the largest per-process-start
/// win for apt/dpkg, which fork+exec thousands of short-lived glibc processes.
fn run_ldconfig(config: &LxeConfig) -> bool {
    for candidate in ["/usr/sbin/ldconfig", "/sbin/ldconfig"] {
        let path = linux_path_in_rootfs(&config.rootfs, candidate);
        if path_exists(&path) {
            println!("lxe: regenerating /etc/ld.so.cache (ldconfig)...");
            return run_linux_process(config, "lxe ldconfig", &path, "") == Some(0);
        }
    }
    log_warn!("lxe ldconfig: ldconfig not found in rootfs; ld.so.cache not generated (library lookups stay slow)");
    false
}

fn ldconfig(config: &mut LxeConfig) {
    let lease = match daemon::acquire_write(config, "ldconfig") {
        Ok(lease) => lease,
        Err(err) => {
            log_fatal!("lxe ldconfig: {}", err);
            process::exit(1);
        }
    };
    let ok = run_ldconfig(config);
    lease.release();
    if !ok { process::exit(1); }
}

fn run_linux_process(config: &LxeConfig, label: &str, path: &str, args: &str) -> Option<u32> {
    crate::elf::diagnose_linux_binary(config, label, path);
    process::release_services();
    let tid = process::lxe_spawn(path, args);
    if tid == u32::MAX {
        log_fatal!("{}: failed to start '{}'", label, path);
        log_error!(
            "{}: check the diagnostics above and missing Linux syscalls in kernel/src/syscall/linux/",
            label
        );
        return None;
    }

    let tracking = daemon::track_process(tid);
    // A short-lived child may already have exited by the time lxed
    // handles TRACK_PROCESS. Reap it exactly once, preserving its status.
    let code = match tracking {
        Ok(()) => process::waitpid(tid),
        Err(err) => match process::try_waitpid(tid) {
            process::STILL_RUNNING => {
                log_warn!("{}: lxed process tracking failed for {}: {}", label, tid, err);
                process::waitpid(tid)
            }
            status => status,
        },
    };
    daemon::untrack_process(tid);
    // A database server or another service goes on without this command. The
    // helpers of a program with windows end with it, see lxegui.
    // One that was started just now may still have to leave the terminal.
    for _ in 0..50 {
        if process::release_services() == 0 {
            break;
        }
        process::sleep(10);
    }
    if code == process::STILL_RUNNING {
        log_warn!("{}: process {} is still running after waitpid", label, tid);
        None
    } else if code == u32::MAX {
        log_error!("{}: wait failed for process {}", label, tid);
        None
    } else {
        let status = crate::exit_status::shell_status(code);
        // Not part of the output of the program, which may go to a file.
        match status {
            0 | crate::exit_status::INTERRUPTED => {}
            _ if status != code => {
                anyos_std::eprintln!("[ERROR]\t{}: '{}' was ended by signal {}", label, path, status - 128)
            }
            _ => anyos_std::eprintln!("[ERROR]\t{}: '{}' exited with status {}", label, path, code),
        }
        Some(status)
    }
}

fn join_args(args: &[&str]) -> String {
    let mut out = String::new();
    for (idx, arg) in args.iter().enumerate() {
        if idx != 0 {
            out.push(' ');
        }
        out.push_str(arg);
    }
    out
}
