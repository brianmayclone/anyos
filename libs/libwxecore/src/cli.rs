use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::{authorization, eprintln, fs, print, println, process};

use crate::config::WxeConfig;

macro_rules! log_ok {
    ($($arg:tt)*) => {
        println!("[OK]\t{}", alloc::format!($($arg)*))
    };
}

// What goes wrong is for the user, not for the next program of a pipeline.
macro_rules! log_warn {
    ($($arg:tt)*) => {
        eprintln!("[WARN]\t{}", alloc::format!($($arg)*))
    };
}

macro_rules! log_error {
    ($($arg:tt)*) => {
        eprintln!("[ERROR]\t{}", alloc::format!($($arg)*))
    };
}

macro_rules! log_fatal {
    ($($arg:tt)*) => {
        eprintln!("[FATAL]\t{}", alloc::format!($($arg)*))
    };
}

pub fn run_cli(raw: &str) {
    if raw == "--msi-pipe" {
        crate::msi::use_profile(&crate::profile::folder());
        crate::msi::worker::run();
        return;
    }
    if raw == "--http-pipe" {
        crate::http::run();
        return;
    }
    if let Some(url) = raw.strip_prefix("--open-page ") {
        process::launch_app("/Applications/Surf.app", &alloc::format!("Surf {url}"));
        return;
    }
    if matches!(raw, "--prepare-system" | "--prepare-install") {
        // Never consult user-controlled arguments or prompt during boot.
        // This path cannot launch a PE or download optional components.
        if process::getuid() != 0 || !anyos_std::authorization::Action::WindowsRuntime.allowed() {
            process::exit(1);
        }
        let mut stock = WxeConfig::defaults();
        if raw == "--prepare-install" {
            // Write only to the installer mount. Guest paths in drive-map
            // must still point at the final booted system.
            let drive = stock.drive_c.clone();
            for path in [&mut stock.root, &mut stock.drive_c, &mut stock.cache, &mut stock.db] {
                path.insert_str(0, "/mnt/target");
            }
            if !crate::rootfs::ensure_layout_for_drive(&stock, &drive)
                || !crate::rootfs::runtime_ready(&stock)
            {
                process::exit(1);
            }
            install_providers(&stock);
            return;
        }
        process::wxe_begin_preparing();
        if !crate::rootfs::runtime_ready(&stock) {
            if !crate::rootfs::ensure_rootfs_layout(&stock) {
                log_warn!("wxe: automatic setup deferred to first launch");
                process::wxe_finish_preparing();
                process::exit(1);
            }
            // Only an update, or a way back from an older version, gets here.
            let later = crate::registry_store::changed_by_older_version();
            if later > 0 {
                log_warn!("wxe: an older version changed {} keys and values of the registry. They are not in use.", later);
            }
        }
        install_providers(&stock);
        adopt_installations();
        log_ok!("wxe: offline runtime ready");
        if !crate::config::register() {
            log_warn!("wxe: cannot register the settings");
        }
        return;
    }
    let config = WxeConfig::load();
    let argv: Vec<&str> = raw.split_ascii_whitespace().collect();

    match argv.first().copied() {
        None | Some("help") | Some("--help") | Some("-h") => usage(),
        Some("status") => status(&config),
        Some("init") => init(&config, &argv[1..]),
        Some("setup") => {
            if !ensure_runtime(&config) {
                process::exit(1);
            }
            log_ok!("wxe: ready at {}", config.drive_c);
        }
        Some("repair") => repair(&config, has_arg(&argv[1..], "--registry")),
        Some("install-powershell") => {
            if !ensure_runtime(&config) {
                process::exit(1);
            }
            // It is there for all users afterwards.
            let _approval = if crate::powershell::installed(&config) { None } else { maintenance(&config, false) };
            if let Err(message) = crate::powershell::install(&config) {
                log_error!("{}", message);
                process::exit(1);
            }
        }
        Some("bootstrap-ms") => bootstrap_ms(&config, &argv[1..]),
        Some("msi") => {
            let Some((action, path)) = raw
                .trim()
                .strip_prefix("msi ")
                .and_then(|s| s.trim().split_once(' '))
            else {
                usage();
                process::exit(1);
            };
            if matches!(action, "/inspect" | "/verify") {
                let path = path.trim().trim_matches('"');
                let result = if action == "/verify" {
                    crate::msi::install::verify(path)
                } else {
                    crate::msi::install::inspect(path)
                };
                if let Err(message) = result {
                    log_error!("{}", message);
                    process::exit(1);
                }
                return;
            }
            if !matches!(action, "/i" | "/x") || !ensure_runtime(&config) {
                process::exit(1);
            }
            if let Err(message) = crate::msi::install::run(
                &config.drive_c,
                path.trim().trim_matches('"'),
                action == "/x",
                false,
            ) {
                log_error!("{}", message);
                process::exit(1);
            }
            crate::start_menu::sync(&config, false);
        }
        Some("inspect") => inspect(&config, &argv[1..]),
        Some("run") => {
            // Only opt into the delimited form with an initial "--". Existing
            // programs may receive their own "--" as a normal argument.
            // Options for the Windows environment come before either form.
            let mut skip = 1;
            let mut build = DEFAULT_BUILD;
            loop {
                if argv.get(skip) == Some(&"--status") {
                    SHOW_STATUS.store(true, core::sync::atomic::Ordering::Relaxed);
                    skip += 1;
                    continue;
                }
                match (argv.get(skip).copied(), argv.get(skip + 1).copied()) {
                    (Some("--env"), Some(entry)) if windows_env(entry) => {}
                    (Some("--env"), _) => {
                        log_error!("wxe run: expected --env NAME=VALUE");
                        process::exit(1);
                    }
                    (Some("--compat-build"), Some(wanted @ ("17763" | "19041" | "19045"))) => build = wanted,
                    (Some("--compat-build"), _) => {
                        log_error!("wxe run: expected compatibility build 17763, 19041 or 19045");
                        process::exit(1);
                    }
                    _ => break,
                }
                skip += 2;
            }
            let argv = &argv[skip - 1..];
            let code = if argv.get(1) == Some(&"--") {
                let text = raw.split_once(" -- ").map_or("", |(_, rest)| rest.trim_start());
                let (path, tail) = text.split_once(" -- ").unwrap_or((text, ""));
                let path = path.trim().trim_matches('"');
                if path.is_empty() {
                    log_error!("wxe run: missing PE path");
                    None
                } else {
                    run(&config, build, &[path, tail])
                }
            } else if let Some((path, tail)) = quoted_program(raw, argv.get(1).copied()) {
                run(&config, build, &[path, tail])
            } else {
                run(&config, build, &argv[1..])
            };
            process::exit(code.map_or(1, reported));
        }
        Some("apps") => {
            if !crate::start_menu::sync(&config, true) {
                process::exit(1);
            }
        }
        // Reads, installs or removes an MSIX package. The rest of the line is
        // a path, or the full name of an installed package.
        Some("package") => {
            let rest = raw.split_once("package ").map_or("", |(_, rest)| rest.trim());
            let (action, name) = rest.split_once(' ').unwrap_or((rest, ""));
            let name = name.trim().trim_matches('"');
            if !matches!(action, "info" | "add" | "remove") || name.is_empty() || name.contains('"') {
                usage();
                process::exit(1);
            }
            if !ensure_runtime(&config) {
                process::exit(1);
            }
            let program = join_native(&config.drive_c, "Windows/System32/appxdeploy.exe");
            let code = launch(&program, &[action, &alloc::format!("\"{name}\"")]).unwrap_or(1);
            process::exit(code);
        }
        // Applications made from the start menu name their shortcut.
        Some("link") => {
            let name = raw.split_once("link ").map_or("", |(_, rest)| rest.trim());
            // A file for the program follows as a full path, as it is.
            let (name, file) = match name.to_ascii_lowercase().find(".lnk /") {
                Some(at) => (&name[..at + 4], Some(&name[at + 5..])),
                None => (name, None),
            };
            if name.contains("..") || file.is_some_and(|file| file.contains(['"', '\0', '\r', '\n'])) || !name.to_ascii_lowercase().ends_with(".lnk") || !ensure_runtime(&config) {
                process::exit(1);
            }
            if let Err(message) = open_link(&config, &join_native(&config.drive_c, name), file) {
                show_error(message);
                process::exit(1);
            }
        }
        Some("libreoffice") => {
            if !libreoffice(&config, &argv[1..]) {
                process::exit(1);
            }
        }
        Some("geekbench") => {
            if !geekbench(&config, &argv[1..]) {
                process::exit(1);
            }
        }
        Some("gimp") => {
            if !gimp(&config, &argv[1..]) {
                process::exit(1);
            }
        }
        Some("shell") => shell(&config, &argv[1..]),
        Some("dlls") => dlls(&config),
        Some("import-ms") => import_ms(&config, &argv[1..]),
        Some(cmd) => {
            log_error!("wxe: unknown command '{}'", cmd);
            usage();
        }
    }
}

fn usage() {
    println!("wxe - Windows Experience Extension");
    println!();
    println!("Usage:");
    println!("  wxe status");
    println!("  wxe setup    (offline, also automatic on first launch)");
    println!("  wxe libreoffice [--version | --writer | --calc | --impress | --draw]    (experimental x64)");
    println!("  wxe init [--bootstrap-ms --accept-microsoft-licenses]");
    println!("  wxe repair [--registry]");
    println!("  wxe bootstrap-ms --accept-microsoft-licenses");
    println!("  wxe install-powershell    (PowerShell 7 from its project, for scripts of setup programs)");
    println!("  wxe apps     (show start menu programs in Applications again)");
    println!("  wxe msi /i|/x|/inspect|/verify <native-package-path>");
    println!("  wxe package info|add <native-package-path> | remove <full-name>    (MSIX)");
    println!("  wxe inspect <windows-pe>");
    println!("  wxe run [--compat-build 17763|19041|19045] <windows-pe> [args...]");
    println!("  wxe run -- <path with spaces> [-- args...]");
    println!("  wxe run --env NAME=VALUE ...    (repeatable, before the other options)");
    println!("  wxe run --status ...    (print the exit code of the program into a pipe or file, too)");
    println!("  wxe geekbench [--sysinfo | --help | --cpu | --gpu-list | --gpu]    (installed x64 Geekbench 7)");
    println!("  wxe gimp [--version]    (installed x64 GIMP)");
    println!("  wxe shell");
    println!("  wxe dlls");
    println!("  wxe import-ms <source>");
}

fn status(config: &WxeConfig) {
    println!("wxe status");
    println!("  abi: windows-x86_64");
    println!(
        "  runtime: {}",
        if crate::rootfs::runtime_ready(config) {
            "ready"
        } else {
            "will be initialized on first launch"
        }
    );
    println!("  nt-profile: {}", config.nt_profile);
    println!("  root: {}", config.root);
    println!("  drive-c: {}", config.drive_c);
    println!(
        "  drive-z: {}",
        if config.drive_z.is_empty() {
            "<disabled>"
        } else {
            config.drive_z.as_str()
        }
    );
    println!("  system32: {}", config.system32());
    println!(
        "  default-cwd: {}{}",
        config.default_drive, config.default_cwd
    );
    println!("  comspec: {}", config.comspec);
    println!("  spawn-syscall: SYS_WXE_SPAWN");
    println!("  loader: PE32+ amd64 and experimental PE32 i386, console and GUI");
    println!(
        "  routes: {} NT services, {} DLL routes, {} UI routes, {} libanyui bindings",
        crate::rootfs::nt_service_count(),
        crate::rootfs::dll_route_count(),
        crate::rootfs::ui_route_count(),
        crate::rootfs::anyui_binding_count()
    );
    println!("  microsoft-payloads: explicit bootstrap/import only");
}

fn maintenance(config: &WxeConfig, repair: bool) -> Option<anyos_std::authorization::Approval> {
    if !config.is_stock() {
        // Private layouts retain the caller's ordinary rights. Never grant a
        // shared-runtime approval based on a configurable destination.
        return None;
    }
    use anyos_std::authorization::Action;
    let action = if repair { Action::WindowsRepair } else { Action::WindowsRuntime };
    match action.request() {
        Ok(guard) => Some(guard),
        Err(error) => {
            log_error!("wxe: {}", error);
            anyos_std::process::exit(1);
        }
    }
}

fn init(config: &WxeConfig, args: &[&str]) {
    let _approval = maintenance(config, false);
    if crate::rootfs::ensure_rootfs_layout(config) {
        log_ok!("wxe root ready at {}", config.root);
        log_ok!("drive C: mapped to {}", config.drive_c);
        log_ok!("ntdll, Win32, UI and libanyui binding manifests installed");
        log_ok!("generated WXE PE DLL payloads installed in System32");
        if has_arg(args, "--bootstrap-ms") {
            log_warn!("Microsoft payload bootstrap requested explicitly");
            let _ = crate::bootstrap::bootstrap_microsoft(
                config,
                has_arg(args, "--accept-microsoft-licenses"),
            );
        } else {
            log_warn!("wxe init does not download Microsoft binaries");
        }
    } else {
        log_error!("wxe init: root layout incomplete");
        anyos_std::process::exit(1);
    }
}

fn repair(config: &WxeConfig, registry: bool) {
    let _approval = maintenance(config, true);
    if registry && !crate::registry_store::renew() {
        log_error!("wxe repair: the registry cannot be renewed");
        anyos_std::process::exit(1);
    }
    if !crate::rootfs::ensure_rootfs_layout(config) {
        log_error!("wxe repair: root layout incomplete");
        anyos_std::process::exit(1);
    }
    fs::unlink(ADOPTED);
    install_providers(config);
    log_ok!("wxe repair: ready at {}", config.drive_c);
}

fn bootstrap_ms(config: &WxeConfig, args: &[&str]) {
    let _approval = maintenance(config, false);
    let _ =
        crate::bootstrap::bootstrap_microsoft(config, has_arg(args, "--accept-microsoft-licenses"));
}

/// The file a command names: relative to the current folder as for every other
/// command, or else to the default folder of drive C:.
fn program_path(config: &WxeConfig, name: &str) -> String {
    if !name.starts_with(['/', '\\']) && drive_from_path(name).is_none() {
        let mut buf = [0u8; 1024];
        let n = fs::getcwd(&mut buf) as usize;
        if let Some(Ok(folder)) = buf.get(..n).map(core::str::from_utf8) {
            // Without "." and "..", which the loader does not accept.
            let path = normalize_windows_cwd(folder.trim_end_matches('\0'), name).replace('\\', "/");
            if crate::rootfs::path_exists(&path) {
                return path;
            }
        }
    }
    resolve_windows_path(config, &config.default_drive, &config.default_cwd, name)
        .unwrap_or_else(|| String::from(name))
}

fn inspect(config: &WxeConfig, args: &[&str]) {
    let Some(path) = args.first() else {
        log_error!("wxe inspect: missing PE path");
        return;
    };
    let native_path = program_path(config, path);
    print!("{}", crate::pe::describe(inspect_file(&native_path)));
}

fn read_exactly(fd: u32, offset: u64, mut buf: &mut [u8]) -> Option<()> {
    if fs::lseek64(fd, offset as i64, fs::SEEK_SET)? != offset {
        return None;
    }
    while !buf.is_empty() {
        let count = fs::read(fd, buf) as usize;
        if count == 0 || count > buf.len() {
            return None;
        }
        buf = &mut buf[count..];
    }
    Some(())
}

fn inspect_file(path: &str) -> Result<crate::pe::PeInfo, &'static str> {
    let fd = fs::open(path, 0);
    if fd == u32::MAX {
        return Err("cannot open PE file");
    }
    let result = crate::pe::inspect_reader(|offset, buf| read_exactly(fd, offset, buf));
    fs::close(fd);
    result
}

/// Why this file cannot start, in words for the person who opened it
fn program_problem(path: &str) -> Option<&'static str> {
    let fd = fs::open(path, 0);
    if fd == u32::MAX {
        return Some(crate::program_check::UNREADABLE);
    }
    let problem = match fs::lseek64(fd, 0, fs::SEEK_END) {
        Some(size) => crate::program_check::problem(size, |at, buf| read_exactly(fd, at, buf).is_some()),
        None => Some(crate::program_check::UNREADABLE),
    };
    fs::close(fd);
    problem
}

/// Programs start without a provider too, so its absence is no error.
fn install_providers(config: &WxeConfig) {
    for problem in crate::providers::install(config) {
        log_warn!("wxe: {}", problem);
    }
}

/// All older installations were looked through. Only administrators change this folder.
const ADOPTED: &str = "/System/var/wxe/db/adopted";

/// Files that installations closed for others while they still ran as root.
/// Services update them with an account of their own. A large installation
/// takes a while, so this is only done until it is complete. What is closed
/// later gets the right owner at once. After `wxe repair` it is done again, for
/// example for a restored backup.
fn adopt_installations() {
    if crate::rootfs::path_exists(ADOPTED) {
        return;
    }
    let started = anyos_std::sys::uptime_ms();
    match process::wxe_adopt() {
        None => log_warn!("wxe: the files of older installations keep their owner"),
        Some([changed, linked, unread]) => {
            if unread == 0 && fs::write_bytes(ADOPTED, b"1\n").is_err() {
                log_warn!("wxe: the next start looks through the installations again");
            }
            if changed + linked + unread == 0 {
                return;
            }
            let seconds = anyos_std::sys::uptime_ms().wrapping_sub(started) / 1000;
            log_ok!("wxe: {} files of older installations belong to {} now, after {} s", changed, "windows-setup", seconds);
            if linked + unread != 0 {
                log_warn!("wxe: {} files with several names and {} folders stay as they are", linked, unread);
            }
        }
    }
}

/// The first start after an update renews the libraries, hands older
/// installations over and starts their services after that. A program that
/// needs one would give up before.
fn wait_for_services() {
    wait_for_start(crate::rootfs::path_exists(ADOPTED));
}

fn tell_update(text: &str, milliseconds: u32) {
    println!("wxe: Windows programs are being updated, please wait");
    if process::desktop_session().is_some() {
        anyos_std::ui::window::show_notification("Windows programs", text, milliseconds);
    }
}

/// The first start after an update can find the kernel at work on the registry
/// of the former version. With a large program such as Office that takes a
/// minute, and nobody should think that the click got lost.
fn wait_for_registry() {
    let started = anyos_std::sys::uptime_ms();
    const AGAIN: u32 = 30_000;
    let mut next = 1000;
    while !crate::registry_store::ready() {
        let waited = anyos_std::sys::uptime_ms().wrapping_sub(started);
        if waited >= next {
            next = waited + AGAIN;
            // Two lines of a notification
            tell_update("One-time preparation after the update. Your program starts in a few minutes.", AGAIN);
        }
        process::sleep(if waited < 100 { 5 } else { 100 });
    }
}

/// `handed_over`: nothing is missing if the system has not begun yet.
fn wait_for_start(handed_over: bool) {
    const LONGEST: u32 = 300_000;
    const NOT_BEGUN: u32 = 30_000; // The system may never begin, such as after a failure.
    let started = anyos_std::sys::uptime_ms();
    let mut told = false;
    loop {
        let waited = anyos_std::sys::uptime_ms().wrapping_sub(started);
        let longest = match process::wxe_prepared() {
            0 if !handed_over => NOT_BEGUN,
            1 => LONGEST,
            _ => return,
        };
        if waited >= longest {
            log_warn!("wxe: the system is not ready for Windows programs after {} s", waited / 1000);
            return;
        }
        if !told && waited >= 1500 {
            told = true;
            tell_update("They are being prepared after the update. The program starts in a moment.", 8000);
        }
        process::sleep(200);
    }
}

fn ensure_runtime(config: &WxeConfig) -> bool {
    if !drive_ready(config) {
        return false;
    }
    if !crate::profile::ensure(config) {
        log_error!("wxe: {}/{} cannot be used, it has to belong to you alone", config.drive_c, crate::profile::folder());
        return false;
    }
    true
}

fn drive_ready(config: &WxeConfig) -> bool {
    if crate::rootfs::runtime_unchanged(config) {
        install_providers(config);
        return true;
    }
    // The start of the system does the same without a question.
    if config.is_stock() {
        wait_for_start(false);
        if crate::rootfs::runtime_unchanged(config) {
            install_providers(config);
            return true;
        }
    }
    let _approval = maintenance(config, false);
    log_ok!("wxe: setting up drive C: and WXE libraries");
    if !crate::rootfs::ensure_rootfs_layout(config) {
        log_error!("wxe: setup failed. Check free space and run wxe repair.");
        return false;
    }
    install_providers(config);
    true
}

fn geekbench(config: &WxeConfig, args: &[&str]) -> bool {
    let option = match args {
        [] | ["--sysinfo"] => "--sysinfo",
        ["--cpu"] => "--cpu",
        ["--gpu-list"] => "--gpu-list",
        ["--gpu"] => "--gpu",
        ["--help"] => "--help",
        _ => {
            log_error!("Usage: wxe geekbench [--sysinfo | --help | --cpu | --gpu-list | --gpu]");
            return false;
        }
    };
    if !ensure_runtime(config) {
        return false;
    }
    for dir in ["Program Files/Geekbench 7", "Geekbench"] {
        let directory = join_native(&config.drive_c, dir);
        let path = join_native(&directory, "geekbench7.exe");
        if crate::rootfs::path_exists(&path) {
            // The x64 console program imports these Visual C++ DLLs before
            // it parses any command line options. Missing them can cause
            // an unbounded allocation loop during C++ initialization.
            let mut missing = false;
            for name in ["MSVCP140.dll", "VCRUNTIME140_1.dll"] {
                if !crate::rootfs::path_exists(&join_native(&directory, name))
                    && !crate::rootfs::path_exists(&join_native(&config.system32(), name))
                {
                    log_error!("wxe geekbench: missing x64 runtime {} in {} or System32", name, directory);
                    missing = true;
                }
            }
            if missing {
                return false;
            }
            log_warn!("wxe geekbench: experimental. Visual C++ support is incomplete.");
            if matches!(option, "--cpu" | "--gpu") {
                log_warn!(
                    "Geekbench Free uploads benchmark results to Geekbench Browser when online."
                );
            }
            return launch(&path, &[option]) == Some(0);
        }
    }
    log_error!(
        "wxe geekbench: copy the installed x64 folder to {}/Geekbench, including geekbench7.exe.",
        config.drive_c
    );
    false
}

fn libreoffice(config: &WxeConfig, args: &[&str]) -> bool {
    let mode = match args {
        [] => "--writer",
        [arg @ ("--writer" | "--calc" | "--impress" | "--draw" | "--version")] => *arg,
        _ => {
            log_error!("Usage: wxe libreoffice [--version | --writer | --calc | --impress | --draw]");
            return false;
        }
    };
    if !ensure_runtime(config) {
        return false;
    }
    for folder in ["Program Files/LibreOffice/program", "LibreOffice/program"] {
        let directory = join_native(&config.drive_c, folder);
        // The Windows launchers normally start this executable after
        // checking for another instance. Let WXE wait for the real process.
        let path = join_native(&directory, "soffice.bin");
        if !crate::rootfs::path_exists(&path) {
            continue;
        }
        for name in ["sal3.dll", "mergedlo.dll", "fundamental.ini", "bootstrap.ini", "soffice.ini"] {
            if !crate::rootfs::path_exists(&join_native(&directory, name)) {
                log_error!("wxe libreoffice: incomplete installation, missing {}", name);
                return false;
            }
        }
        for name in ["msvcp140.dll", "msvcp140_1.dll", "msvcp140_2.dll", "vcruntime140_1.dll"] {
            if !crate::rootfs::path_exists(&join_native(&directory, name))
                && !crate::rootfs::path_exists(&join_native(&config.system32(), name))
            {
                log_error!("wxe libreoffice: missing x64 runtime {} in {} or System32", name, directory);
                return false;
            }
        }
        // A missing user registry triggers a C++ exception during the UNO
        // bootstrap. Provision an empty registry for new profiles only.
        let mut profile = crate::profile::native(config, "Users/Default/AppData/Roaming");
        for component in ["LibreOffice", "4", "user"] {
            profile = join_native(&profile, component);
            if !crate::rootfs::ensure_dir(&profile) {
                log_error!("wxe libreoffice: cannot create {}", profile);
                return false;
            }
        }
        let registry = join_native(&profile, "registrymodifications.xcu");
        let empty = br#"<?xml version="1.0" encoding="UTF-8"?>
<oor:items xmlns:oor="http://openoffice.org/2001/registry"/>"#;
        if !crate::rootfs::path_exists(&registry) && fs::write_bytes(&registry, empty).is_err() {
            log_error!("wxe libreoffice: cannot create user registry");
            return false;
        }
        return if mode == "--version" {
            launch(&path, &[mode]) == Some(0)
        } else {
            launch(&path, &["--nologo", "--norestore", mode]) == Some(0)
        };
    }
    log_error!("wxe libreoffice: copy the Windows x64 installation to {}/LibreOffice", config.drive_c);
    false
}

fn gimp(config: &WxeConfig, args: &[&str]) -> bool {
    let console = args == ["--version"];
    if !args.is_empty() && !console {
        log_error!("Usage: wxe gimp [--version]");
        return false;
    }
    if !ensure_runtime(config) {
        return false;
    }
    for dir in ["Program Files/GIMP 2", "GIMP", "Program Files/GIMP 3"] {
        let bin = join_native(&join_native(&config.drive_c, dir), "bin");
        let prefix = if console { "gimp-console" } else { "gimp" };
        for version in ["2.10", "3.0", "3.2"] {
            let path = join_native(&bin, &alloc::format!("{}-{}.exe", prefix, version));
            if crate::rootfs::path_exists(&path) {
                for dll in ["libglib-2.0-0.dll", "libgobject-2.0-0.dll"] {
                    if !crate::rootfs::path_exists(&join_native(&bin, dll)) {
                        log_error!(
                            "wxe gimp: missing {}. Copy the complete x64 GIMP directory.",
                            dll
                        );
                        return false;
                    }
                }
                log_warn!("wxe gimp: experimental. GTK and Win32 support is incomplete.");
                return launch(&path, args) == Some(0);
            }
        }
    }
    log_error!("wxe gimp: copy the extracted Windows x64 GIMP folder to {}/GIMP (including bin, lib, etc and share).", config.drive_c);
    false
}

// A compound document signature alone also matches old Office documents.
// Read only the header and the first directory entry, even for large packages.
fn installer_database(fd: u32) -> bool {
    const PACKAGE: [u8; 16] = [
        0x84, 0x10, 0x0c, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46,
    ];
    let mut header = [0; 512];
    if fs::read(fd, &mut header) != 512
        || header[..8] != [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]
        || header[28..30] != [0xfe, 0xff]
    {
        return false;
    }
    let shift = match (&header[26..28], &header[30..32]) {
        ([3, 0], [9, 0]) => 9,
        ([4, 0], [12, 0]) => 12,
        _ => return false,
    };
    let sector = u32::from_le_bytes([header[48], header[49], header[50], header[51]]);
    if sector >= 0xffff_fffa {
        return false;
    }
    let offset = (i64::from(sector) + 1) << shift;
    let mut root = [0; 128];
    fs::lseek64(fd, offset, fs::SEEK_SET) == Some(offset as u64)
        && fs::read(fd, &mut root) == 128
        && root[66] == 5
        && root[80..96] == PACKAGE
}

/// A program path in quotes may contain spaces. `first` is a slice of `raw`.
fn quoted_program<'a>(raw: &'a str, first: Option<&str>) -> Option<(&'a str, &'a str)> {
    let at = (first?.as_ptr() as usize).checked_sub(raw.as_ptr() as usize)?;
    let (path, tail) = raw.get(at..)?.strip_prefix('"')?.split_once('"')?;
    (!path.is_empty()).then(|| (path, tail.trim_start()))
}

/// Reports a failed start from the desktop in the dialog host of WXE.
pub fn show_error(message: &str) {
    println!("wxe: {}", message);
    // The caption is as long as the number before it says.
    let args = alloc::format!("wxeui 48 15 Windows program{}", message);
    let tid = process::spawn("/System/bin/wxeui", &args);
    if tid != 0 && tid != u32::MAX {
        process::waitpid(tid);
    }
}

/// `file` is what the program opens, a path of anyOS.
fn open_link(config: &WxeConfig, path: &str, file: Option<&str>) -> Result<(), &'static str> {
    let link = crate::start_menu::read(path).ok_or("WXE could not read this shortcut.")?;
    let program = crate::start_menu::program(config, &link).ok_or("The program of this shortcut is missing.")?;
    let mut arguments = link.arguments.clone();
    if let Some(file) = file {
        let file = crate::profile::shown(config, file);
        arguments = crate::file_types::arguments(&crate::start_menu::file_types(config), &link.target, &file);
    }
    launch(&program, &[&arguments]).map(|_| ()).ok_or("WXE could not start this Windows program.")
}

/// Desktop opens are always literal native paths, never CLI subcommands.
pub fn open_document(path: &str) -> Result<(), &'static str> {
    if !path.starts_with('/') || path.len() > 255 || path.contains(['"', '\0', '\r', '\n']) {
        return Err("WXE cannot open this file name.");
    }
    let ext = path.rsplit_once('.').map(|(_, ext)| ext).unwrap_or("");
    let msi = ext.eq_ignore_ascii_case("msi");
    let link = ext.eq_ignore_ascii_case("lnk");
    if !msi && !link && !ext.eq_ignore_ascii_case("exe") {
        return Err("WXE opens Windows programs and Windows Installer packages.");
    }
    wait_for_registry();
    if let Some(message) = crate::registry_store::trouble() {
        return Err(message);
    }
    let config = WxeConfig::load();
    if !ensure_runtime(&config) {
        return Err("WXE setup failed. Check free space and run wxe repair.");
    }
    if link {
        return open_link(&config, path, None);
    }
    if !msi {
        if let Some(problem) = program_problem(path) {
            return Err(problem);
        }
        return launch(path, &[]).map(|_| ()).ok_or("WXE could not start this Windows program.");
    }
    let fd = fs::open(path, 0);
    if fd == u32::MAX {
        return Err("This installation package cannot be read. Check that the file still exists and that you may open it.");
    }
    let package = installer_database(fd);
    fs::close(fd);
    if !package {
        return Err("This installation package is damaged or incomplete. Download it again.");
    }
    // The native installer shows what it installs and where. Packages with
    // actions or files next to them need the Windows one. It runs as a 32-bit
    // program because most packages bring 32-bit actions.
    // It also asks for an administrator, which other accounts need.
    let native = if process::wxe_administrator() {
        crate::msi::install::run(&config.drive_c, path, false, true)
    } else {
        Err(crate::msi::transaction::UNSUPPORTED)
    };
    match native {
        Err(crate::msi::transaction::UNSUPPORTED) => {}
        result => {
            crate::start_menu::sync(&config, false);
            return result;
        }
    }
    let engine = join_native(&config.drive_c, "Windows/SysWOW64/msiexec.exe");
    let quoted = alloc::format!("\"{}\"", path);
    // It asks first, and it tells the user how it ended.
    match launch(&engine, &["/i", &quoted, "/qf+"]) {
        Some(0 | 1641 | 3010) => Ok(()),
        // The installer explains its own results, a cancellation needs no word.
        Some(code) if code < 0x10000 => {
            println!("wxe: Windows Installer ended with {}", code);
            Ok(())
        }
        _ => Err("Windows Installer could not be started."),
    }
}

/// Hand NAME=VALUE to the first Windows process, see the kernel's
/// `default_environment_entries`. The caller's own environment is unchanged.
fn windows_env(entry: &str) -> bool {
    let Some((name, value)) = entry.split_once('=') else {
        return false;
    };
    !name.is_empty()
        && name.len() <= 56
        && value.len() <= 256
        && anyos_std::env::set(&anyos_std::format!("WXE_ENV_{}", name), value) == 0
}

/// The Windows build that programs see unless the caller selects another.
const DEFAULT_BUILD: &str = "19045";

/// `wxe run --status`: the line with the exit code is wanted in any case.
static SHOW_STATUS: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// The exit code of a Windows program as that of `wxe run`. The last three
/// numbers mean something else to whoever waits, so -1, -2 and -3 become 255,
/// 254 and 253, as in other shells.
fn reported(code: u32) -> u32 {
    if code >= u32::MAX - 2 { code & 0xff } else { code }
}

/// Runs a program to its end. `None` if it did not start.
fn run(config: &WxeConfig, build: &str, args: &[&str]) -> Option<u32> {
    let Some(path) = args.first() else {
        log_error!("wxe run: missing PE path");
        return None;
    };
    wait_for_registry();
    if let Some(message) = crate::registry_store::trouble() {
        log_error!("wxe run: {}", message);
        return None;
    }
    let native_path = program_path(config, path);
    // cmd.exe runs batch files, as it does for programs that start them.
    let kind = native_path.len().checked_sub(4).and_then(|at| native_path.get(at..)).unwrap_or("");
    let (native_path, batch) = if kind.eq_ignore_ascii_case(".cmd") || kind.eq_ignore_ascii_case(".bat") {
        let file = crate::profile::shown(config, &native_path);
        (join_native(&config.system32(), "cmd.exe"), Some(alloc::format!("/c \"\"{}\" {}\"", file, join_args(&args[1..]))))
    } else {
        (native_path, None)
    };
    let line = batch.as_deref().map(|line| [line]);
    let arguments = line.as_ref().map_or(&args[1..], |line| &line[..]);
    // The launcher is short-lived. Keep this selector out of the Windows
    // arguments, the persistent configuration and the shared DLL directory.
    if !ensure_runtime(config) || anyos_std::env::set("WXE_COMPAT_BUILD", build) != 0 {
        return None;
    }
    launch(&native_path, arguments)
}

/// Nobody agreed that a program runs with the rights of an administrator.
const ERROR_CANCELLED: u32 = 1223;

fn launch(native_path: &str, args: &[&str]) -> Option<u32> {
    let pe = match inspect_file(native_path) {
        Ok(pe) => pe,
        Err(problem) => {
            let found = crate::rootfs::path_exists(native_path);
            log_error!("wxe run: {}: {}", native_path, if found { problem } else { "there is no such file" });
            return None;
        }
    };
    if !pe.launchable_tier0() {
        log_error!(
            "wxe run: unsupported {} {} {}. Requires a PE32+ amd64 or PE32 i386 console or GUI executable.",
            pe.format_name(),
            pe.machine_name(),
            if pe.is_dll { "DLL" } else { pe.subsystem_name() }
        );
        return None;
    }
    wait_for_services();
    let config = WxeConfig::load();
    crate::environment::publish(&config.drive_c);
    let tid = if authorization::windows_needs_admin(native_path) {
        match authorization::run_windows_as_admin(native_path, &join_args(args)) {
            Ok(tid) => tid,
            Err(authorization::Refused::Failed) => u32::MAX,
            Err(why) => {
                log_warn!("wxe run: {} needs an administrator, and nobody agreed ({:?})", native_path, why);
                return Some(ERROR_CANCELLED);
            }
        }
    } else {
        process::wxe_spawn(native_path, &join_args(args))
    };
    if tid == u32::MAX {
        log_fatal!("wxe run: failed to start '{}'", native_path);
        log_error!("wxe run: check PE subsystem, TLS callbacks, imports and WXE DLL status");
        return None;
    }
    let code = process::waitpid(tid);
    // It is not part of what the program says, so it stays out of its file.
    if fs::isatty(1) == 1 || SHOW_STATUS.load(core::sync::atomic::Ordering::Relaxed) {
        // Keep the entire status in one write when the kernel is logging exits.
        let status = alloc::format!("wxe run: process {} exited with {}\n", tid, code);
        anyos_std::io::_print_str(&status);
    }
    // It may have been a setup program.
    crate::start_menu::sync(&config, false);
    Some(code)
}

fn shell(config: &WxeConfig, args: &[&str]) {
    if !ensure_runtime(config) {
        return;
    }
    let force_builtin = args.iter().any(|arg| *arg == "--builtin");
    if !force_builtin && start_comspec(config) {
        return;
    }
    if !force_builtin {
        log_warn!(
            "{} is not startable yet; using WXE bootstrap shell",
            config.comspec
        );
    }

    let mut drive = if config.default_drive.is_empty() {
        String::from("C:")
    } else {
        config.default_drive.clone()
    };
    let mut cwd = if config.default_cwd.is_empty() {
        String::from("\\")
    } else {
        normalize_windows_cwd("\\", &config.default_cwd)
    };

    println!("WXE Shell [{}]", config.nt_profile);
    println!("Type 'help' for builtins, 'exit' to leave.");

    let mut line_buf = [0u8; 512];
    loop {
        print!("{}{}> ", drive, cwd);
        let len = read_line(&mut line_buf);
        if len == 0 {
            continue;
        }
        let line = core::str::from_utf8(&line_buf[..len]).unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let tokens = anyos_std::shell::tokenize(line);
        if tokens.is_empty() {
            continue;
        }
        let cmd = tokens[0].as_str();

        if ascii_eq(cmd, "exit") {
            break;
        } else if ascii_eq(cmd, "help") {
            shell_help();
        } else if is_drive_switch(cmd) && tokens.len() == 1 {
            let next_drive = normalize_drive(cmd);
            if drive_root(config, &next_drive).is_some() {
                drive = next_drive;
            } else {
                log_error!("drive {} is not mapped", cmd);
            }
        } else if ascii_eq(cmd, "cd") || ascii_eq(cmd, "chdir") {
            if tokens.len() == 1 {
                println!("{}{}", drive, cwd);
            } else {
                shell_cd(config, &mut drive, &mut cwd, tokens[1].as_str());
            }
        } else if ascii_eq(cmd, "pwd") {
            println!("{}{}", drive, cwd);
        } else if ascii_eq(cmd, "dir") {
            let target = tokens.get(1).map(|s| s.as_str()).unwrap_or(".");
            shell_dir(config, &drive, &cwd, target);
        } else if ascii_eq(cmd, "echo") {
            shell_echo(&tokens[1..]);
        } else if ascii_eq(cmd, "type") {
            shell_type(config, &drive, &cwd, &tokens[1..]);
        } else if ascii_eq(cmd, "copy") {
            shell_copy(config, &drive, &cwd, &tokens[1..]);
        } else if ascii_eq(cmd, "del") || ascii_eq(cmd, "erase") {
            shell_delete(config, &drive, &cwd, &tokens[1..]);
        } else if ascii_eq(cmd, "mkdir") || ascii_eq(cmd, "md") {
            shell_mkdir(config, &drive, &cwd, &tokens[1..]);
        } else if ascii_eq(cmd, "cls") {
            print!("\x1b[2J\x1b[H");
        } else if ascii_eq(cmd, "ver") {
            println!("WXE Command Shell [{}]", config.nt_profile);
        } else if ascii_eq(cmd, "path") {
            shell_path(config, &drive, &cwd);
        } else if ascii_eq(cmd, "where") {
            shell_where(config, &drive, &cwd, &tokens[1..]);
        } else if ascii_eq(cmd, "set") {
            shell_set(config, &drive, &cwd, &tokens[1..]);
        } else if ascii_eq(cmd, "inspect") {
            if let Some(target) = tokens.get(1) {
                shell_inspect(config, &drive, &cwd, target);
            } else {
                log_error!("inspect: missing PE path");
            }
        } else if ascii_eq(cmd, "run") {
            if let Some(target) = tokens.get(1) {
                shell_run(config, &drive, &cwd, target, &tokens[2..]);
            } else {
                log_error!("run: missing PE path");
            }
        } else {
            shell_run(config, &drive, &cwd, cmd, &tokens[1..]);
        }
    }
}

fn start_comspec(config: &WxeConfig) -> bool {
    let Some(native_path) = resolve_windows_path(config, "C:", "\\", &config.comspec) else {
        return false;
    };
    // The shell of WXE itself shows more than its cmd.exe for batch files.
    if fs::read_to_vec(&native_path).map_or(true, |image| crate::rootfs::own_command(&image)) {
        return false;
    }

    let tid = process::wxe_spawn(&native_path, "");
    if tid == u32::MAX {
        log_warn!(
            "wxe shell: found {}, but WXE could not start it yet",
            config.comspec
        );
        return false;
    }
    let code = process::waitpid(tid);
    println!("{} exited with {}", config.comspec, code);
    true
}

fn dlls(config: &WxeConfig) {
    println!("wxe dlls");
    println!("  system32: {}", config.system32());
    println!("  manifests:");
    println!(
        "    {} ({} services)",
        crate::rootfs::nt_services_path(config),
        crate::rootfs::nt_service_count()
    );
    println!(
        "    {} ({} routes)",
        crate::rootfs::dll_routes_path(config),
        crate::rootfs::dll_route_count()
    );
    println!(
        "    {} ({} UI routes)",
        crate::rootfs::ui_routes_path(config),
        crate::rootfs::ui_route_count()
    );
    println!(
        "    {} ({} libanyui bindings)",
        crate::rootfs::anyui_bindings_path(config),
        crate::rootfs::anyui_binding_count()
    );
    for dll in crate::rootfs::expected_dlls() {
        let path = crate::rootfs::installed_dll_path(config, dll);
        let state = if crate::rootfs::path_exists(&path) {
            "installed"
        } else {
            "missing"
        };
        println!("  {:<44} {}", dll, state);
    }
}

fn import_ms(config: &WxeConfig, args: &[&str]) {
    let source = args.first().copied().unwrap_or("<missing>");
    if source == "bootstrap" || source == "sysinternals" || source == "edit" {
        bootstrap_ms(config, args);
        return;
    }
    println!("wxe import-ms {}", source);
    log_warn!("Microsoft payload import is planned but not implemented yet");
    log_warn!("imports will require explicit Microsoft license acceptance");
    log_warn!("wxe will not bundle, mirror, or silently download Microsoft OS binaries");
    println!("planned sources:");
    println!("  windows-media <path>     import from user-provided Windows install media");
    println!("  official-package <id>    fetch a Microsoft-published redistributable package");
    println!("  sysinternals <tool>      open/fetch from Microsoft's Sysinternals source");
}

fn has_arg(args: &[&str], needle: &str) -> bool {
    args.iter().any(|arg| *arg == needle)
}

fn join_args(args: &[&str]) -> String {
    let mut out = String::new();
    for (idx, arg) in args.iter().enumerate() {
        if idx > 0 {
            out.push(' ');
        }
        out.push_str(arg);
    }
    out
}

fn join_string_args(args: &[String]) -> String {
    let mut out = String::new();
    for (idx, arg) in args.iter().enumerate() {
        if idx > 0 {
            out.push(' ');
        }
        out.push_str(arg);
    }
    out
}

fn shell_help() {
    println!("Builtins:");
    println!("  cd <path>        change WXE directory");
    println!("  C:               switch to drive C");
    println!("  dir [path]       list a WXE directory");
    println!("  copy <src> <dst> copy a file");
    println!("  del <path>       delete a file");
    println!("  echo [text]      print text");
    println!("  mkdir <path>     create a directory");
    println!("  type <path>      print a file");
    println!("  cls              clear the screen");
    println!("  path             show WXE executable search path");
    println!("  where <cmd>      locate an executable");
    println!("  inspect <exe>    inspect a PE32 or PE32+ image");
    println!("  run <exe> [args] run a PE32 or PE32+ program");
    println!("  exit             leave WXE shell");
}

fn shell_cd(config: &WxeConfig, drive: &mut String, cwd: &mut String, target: &str) {
    let next_drive = drive_from_path(target).unwrap_or_else(|| drive.clone());
    if drive_root(config, &next_drive).is_none() {
        log_error!("cd: drive {} is not mapped", next_drive);
        return;
    }
    let next_cwd = normalize_windows_cwd(cwd, strip_drive(target));
    let native = resolve_windows_path(config, &next_drive, "\\", &next_cwd);
    if let Some(path) = native {
        if fs::read_dir(&path).is_err() {
            log_error!("cd: directory not found: {}{}", next_drive, next_cwd);
            return;
        }
        *drive = next_drive;
        *cwd = next_cwd;
    } else {
        log_error!("cd: unsupported drive");
    }
}

fn shell_dir(config: &WxeConfig, drive: &str, cwd: &str, target: &str) {
    let Some(native) = resolve_windows_path(config, drive, cwd, target) else {
        log_error!("dir: unsupported drive");
        return;
    };
    match fs::read_dir(&native) {
        Ok(mut entries) => {
            println!(" Directory of {}", display_windows_path(drive, cwd, target));
            while let Some(entry) = entries.next() {
                if entry.file_type == 1 {
                    println!("  <DIR>      {}", entry.name);
                } else {
                    println!("  {:>8}  {}", entry.size, entry.name);
                }
            }
        }
        Err(_) => log_error!("dir: failed to read '{}'", native),
    }
}

fn shell_echo(args: &[String]) {
    for (idx, arg) in args.iter().enumerate() {
        if idx > 0 {
            print!(" ");
        }
        print!("{}", arg);
    }
    println!();
}

fn shell_type(config: &WxeConfig, drive: &str, cwd: &str, args: &[String]) {
    if args.is_empty() {
        log_error!("type: missing file");
        return;
    }
    for target in args {
        let Some(native) = resolve_windows_path(config, drive, cwd, target) else {
            log_error!("type: unsupported drive");
            continue;
        };
        match fs::read_to_vec(&native) {
            Ok(data) => match core::str::from_utf8(&data) {
                Ok(text) => print!("{}", text),
                Err(_) => {
                    for byte in data {
                        match byte {
                            b'\n' | b'\r' | b'\t' => print!("{}", byte as char),
                            b' '..=b'~' => print!("{}", byte as char),
                            _ => print!("."),
                        }
                    }
                    println!();
                }
            },
            Err(_) => log_error!("type: failed to read '{}'", native),
        }
    }
}

fn shell_copy(config: &WxeConfig, drive: &str, cwd: &str, args: &[String]) {
    if args.len() < 2 {
        log_error!("copy: usage: copy <source> <target>");
        return;
    }
    let Some(src) = resolve_windows_path(config, drive, cwd, &args[0]) else {
        log_error!("copy: unsupported source drive");
        return;
    };
    let Some(mut dst) = resolve_windows_path(config, drive, cwd, &args[1]) else {
        log_error!("copy: unsupported target drive");
        return;
    };
    if fs::read_dir(&dst).is_ok() {
        dst = join_native(&dst, windows_basename(&args[0]));
    }
    if copy_native_file(&src, &dst) {
        println!("        1 file(s) copied.");
    } else {
        log_error!("copy: failed to copy '{}' to '{}'", src, dst);
    }
}

fn shell_delete(config: &WxeConfig, drive: &str, cwd: &str, args: &[String]) {
    if args.is_empty() {
        log_error!("del: missing file");
        return;
    }
    for target in args {
        let Some(native) = resolve_windows_path(config, drive, cwd, target) else {
            log_error!("del: unsupported drive");
            continue;
        };
        if fs::unlink(&native) == 0 {
            println!("Deleted {}", target);
        } else {
            log_error!("del: failed to delete '{}'", native);
        }
    }
}

fn shell_mkdir(config: &WxeConfig, drive: &str, cwd: &str, args: &[String]) {
    if args.is_empty() {
        log_error!("mkdir: missing directory");
        return;
    }
    for target in args {
        let Some(native) = resolve_windows_path(config, drive, cwd, target) else {
            log_error!("mkdir: unsupported drive");
            continue;
        };
        if fs::mkdir(&native) != 0 && fs::read_dir(&native).is_err() {
            log_error!("mkdir: failed to create '{}'", native);
        }
    }
}

fn shell_path(config: &WxeConfig, drive: &str, cwd: &str) {
    println!("{}{}", drive, cwd);
    for path in executable_search_paths() {
        println!("{}", path);
    }
    println!("C:\\Program Files\\Sysinternals");
    println!("C:\\Program Files\\Microsoft\\Edit");
    println!("C:\\ProgramData\\WXE\\Installers");
    println!("System32 native: {}", config.system32());
}

fn shell_where(config: &WxeConfig, drive: &str, cwd: &str, args: &[String]) {
    if args.is_empty() {
        log_error!("where: missing command");
        return;
    }
    for target in args {
        match resolve_executable_path(config, drive, cwd, target) {
            Some(native) => println!("{}", native),
            None => log_error!("where: '{}' not found", target),
        }
    }
}

fn shell_set(config: &WxeConfig, drive: &str, cwd: &str, args: &[String]) {
    if args.is_empty() {
        println!("COMSPEC={}", config.comspec);
        println!("SystemDrive=C:");
        println!("SystemRoot=C:\\Windows");
        println!("USERPROFILE=C:\\{}", crate::profile::folder().replace('/', "\\"));
        println!("CD={}{}", drive, cwd);
        print!("PATH={}{}", drive, cwd);
        for path in executable_search_paths() {
            print!(";C:{}", path);
        }
        println!();
        return;
    }
    log_warn!("set: environment mutation is not persisted yet");
    for arg in args {
        println!("{}", arg);
    }
}

fn shell_inspect(config: &WxeConfig, drive: &str, cwd: &str, target: &str) {
    let Some(native) = resolve_windows_path(config, drive, cwd, target) else {
        log_error!("inspect: unsupported drive");
        return;
    };
    print!("{}", crate::pe::describe(inspect_file(&native)));
}

fn shell_run(config: &WxeConfig, drive: &str, cwd: &str, target: &str, args: &[String]) {
    let Some(native) = resolve_executable_path(config, drive, cwd, target) else {
        log_error!("run: '{}' not found", target);
        return;
    };
    let child_args = join_string_args(args);
    wait_for_services();
    let tid = process::wxe_spawn(&native, &child_args);
    if tid == u32::MAX {
        log_error!("run: failed to start '{}'", native);
        return;
    }
    let code = process::waitpid(tid);
    println!("process {} exited with {}", tid, code);
}

fn resolve_executable_path(
    config: &WxeConfig,
    drive: &str,
    cwd: &str,
    target: &str,
) -> Option<String> {
    if has_path_component(target) {
        return first_existing_candidate(config, drive, cwd, target);
    }

    if let Some(native) = first_existing_candidate(config, drive, cwd, target) {
        return Some(native);
    }

    for search_cwd in executable_search_paths() {
        if let Some(native) = first_existing_candidate(config, "C:", search_cwd, target) {
            return Some(native);
        }
    }

    let file_name = executable_file_name(target);
    for search_cwd in recursive_executable_search_paths() {
        let Some(root) = resolve_windows_path(config, "C:", "\\", search_cwd) else {
            continue;
        };
        if let Some(native) = find_executable_recursive(&root, &file_name, 4) {
            return Some(native);
        }
    }
    None
}

fn first_existing_candidate(
    config: &WxeConfig,
    drive: &str,
    cwd: &str,
    target: &str,
) -> Option<String> {
    let mut candidate = String::from(target);
    if let Some(native) = existing_windows_path(config, drive, cwd, &candidate) {
        return Some(native);
    }
    if !has_extension(target) {
        candidate.push_str(".exe");
        return existing_windows_path(config, drive, cwd, &candidate);
    }
    None
}

fn existing_windows_path(
    config: &WxeConfig,
    drive: &str,
    cwd: &str,
    target: &str,
) -> Option<String> {
    let native = resolve_windows_path(config, drive, cwd, target)?;
    if crate::rootfs::path_exists(&native) {
        Some(native)
    } else {
        None
    }
}

fn executable_search_paths() -> &'static [&'static str] {
    &[
        "\\Windows\\System32",
        "\\Windows",
        "\\Program Files\\Sysinternals",
        "\\Program Files\\Microsoft\\Edit",
        "\\ProgramData\\WXE\\Installers",
    ]
}

fn recursive_executable_search_paths() -> &'static [&'static str] {
    &["\\Program Files\\Microsoft\\Edit"]
}

fn executable_file_name(target: &str) -> String {
    let base = windows_basename(target);
    if has_extension(base) {
        String::from(base)
    } else {
        alloc::format!("{}.exe", base)
    }
}

fn find_executable_recursive(native_dir: &str, file_name: &str, depth: u32) -> Option<String> {
    let Ok(mut entries) = fs::read_dir(native_dir) else {
        return None;
    };
    while let Some(entry) = entries.next() {
        let path = join_native(native_dir, &entry.name);
        if entry.file_type == 1 {
            if depth > 0 {
                if let Some(found) = find_executable_recursive(&path, file_name, depth - 1) {
                    return Some(found);
                }
            }
        } else if ascii_eq(&entry.name, file_name) {
            return Some(path);
        }
    }
    None
}

fn has_path_component(target: &str) -> bool {
    target.contains('\\') || target.contains('/') || drive_from_path(target).is_some()
}

fn has_extension(target: &str) -> bool {
    windows_basename(target).contains('.')
}

fn windows_basename(path: &str) -> &str {
    path.rsplit(|c| c == '\\' || c == '/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(path)
}

fn display_windows_path(drive: &str, cwd: &str, target: &str) -> String {
    if target == "." || target.is_empty() {
        alloc::format!("{}{}", drive, cwd)
    } else if is_absolute_windows_path(target) || drive_from_path(target).is_some() {
        String::from(target)
    } else if cwd == "\\" {
        alloc::format!("{}\\{}", drive, target)
    } else {
        alloc::format!("{}{}\\{}", drive, cwd, target)
    }
}

fn resolve_windows_path(
    config: &WxeConfig,
    current_drive: &str,
    current_cwd: &str,
    raw: &str,
) -> Option<String> {
    if raw.starts_with('/') {
        return Some(String::from(raw));
    }

    let drive = drive_from_path(raw).unwrap_or_else(|| normalize_drive(current_drive));
    let root = drive_root(config, &drive)?;
    let without_drive = strip_drive(raw);
    let win_path = if is_absolute_windows_path(without_drive) {
        normalize_windows_cwd("\\", without_drive)
    } else {
        normalize_windows_cwd(current_cwd, without_drive)
    };

    let parts: Vec<&str> = win_path.split(['\\', '/']).filter(|part| !part.is_empty()).collect();
    let path = parts.join("/");
    if drive == "C:" {
        return Some(crate::profile::native(config, &path));
    }
    Some(join_native(root, &path))
}

fn normalize_windows_cwd(current: &str, raw: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !is_absolute_windows_path(raw) {
        push_path_parts(&mut parts, current);
    }
    push_path_parts(&mut parts, raw);

    if parts.is_empty() {
        return String::from("\\");
    }
    let mut out = String::from("\\");
    for (idx, part) in parts.iter().enumerate() {
        if idx > 0 {
            out.push('\\');
        }
        out.push_str(part);
    }
    out
}

fn push_path_parts(parts: &mut Vec<String>, raw: &str) {
    for part in strip_drive(raw).split(|c| c == '\\' || c == '/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            parts.pop();
        } else {
            parts.push(String::from(part));
        }
    }
}

fn drive_root<'a>(config: &'a WxeConfig, drive: &str) -> Option<&'a str> {
    if ascii_eq(drive, "C:") {
        Some(config.drive_c.as_str())
    } else if ascii_eq(drive, "Z:") && !config.drive_z.is_empty() {
        Some(config.drive_z.as_str())
    } else {
        None
    }
}

fn drive_from_path(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        Some(normalize_drive(&raw[..2]))
    } else {
        None
    }
}

fn strip_drive(raw: &str) -> &str {
    let bytes = raw.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        &raw[2..]
    } else {
        raw
    }
}

fn normalize_drive(raw: &str) -> String {
    let bytes = raw.as_bytes();
    if bytes.is_empty() {
        return String::from("C:");
    }
    let letter = bytes[0].to_ascii_uppercase() as char;
    let mut out = String::new();
    out.push(letter);
    out.push(':');
    out
}

fn is_drive_switch(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    bytes.len() == 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic()
}

fn is_absolute_windows_path(raw: &str) -> bool {
    raw.starts_with('\\') || raw.starts_with('/')
}

fn ascii_eq(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

fn join_native(base: &str, leaf: &str) -> String {
    if base.ends_with('/') {
        alloc::format!("{}{}", base, leaf)
    } else {
        alloc::format!("{}/{}", base, leaf)
    }
}

fn copy_native_file(src: &str, dst: &str) -> bool {
    let in_fd = fs::open(src, 0);
    if in_fd == u32::MAX {
        return false;
    }

    let out_fd = fs::open(dst, fs::O_WRITE | fs::O_CREATE | fs::O_TRUNC);
    if out_fd == u32::MAX {
        let _ = fs::close(in_fd);
        return false;
    }

    let mut ok = true;
    let mut buf = [0u8; 4096];
    loop {
        let n = fs::read(in_fd, &mut buf);
        if n == u32::MAX {
            ok = false;
            break;
        }
        if n == 0 {
            break;
        }
        let mut written = 0usize;
        while written < n as usize {
            let m = fs::write(out_fd, &buf[written..n as usize]);
            if m == u32::MAX || m == 0 {
                ok = false;
                break;
            }
            written += m as usize;
        }
        if !ok {
            break;
        }
    }

    let _ = fs::close(in_fd);
    let _ = fs::close(out_fd);
    ok
}

fn read_line(buf: &mut [u8]) -> usize {
    let mut pos = 0usize;
    loop {
        let mut byte = [0u8; 1];
        let n = fs::read(0, &mut byte);
        if n == 0 {
            process::sleep(10);
            continue;
        }
        if n == u32::MAX {
            break;
        }
        match byte[0] {
            b'\n' | b'\r' => {
                print!("\n");
                break;
            }
            8 | 127 => {
                if pos > 0 {
                    pos -= 1;
                    print!("\x08 \x08");
                }
            }
            c if c >= b' ' => {
                if pos < buf.len() {
                    buf[pos] = c;
                    pos += 1;
                    print!("{}", c as char);
                }
            }
            _ => {}
        }
    }
    pos
}
