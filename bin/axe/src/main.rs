#![no_std]
#![no_main]
anyos_std::entry!(main);
#[path = "../../../system/compositor/shared/src/dock_icon.rs"]
mod dock_icon;
mod abi;
mod ahead;
mod apps;
mod camera;
mod folders;
mod installer;
mod keeper;
mod microphone;
mod library;
mod nearby;
mod play;
mod repo;
mod running;
mod services;
mod session;
mod signature;
mod store;
mod wake;
mod worker;
use anyos_std::{println, process};
use core::sync::atomic::Ordering;

fn run(path: &str, args: &str) -> ! {
    let tid = process::axe_spawn(path, args);
    if tid == 0 || tid == u32::MAX {
        println!("axe: cannot start {}", path);
        process::exit(1)
    }
    process::exit(process::waitpid(tid));
}

// Exercise two independently linked Bionic processes. Bound the total wait
// so a failed endpoint never leaves a test server running in the background.
fn binder_test() -> ! {
    let mut tids = [0u32; 2];
    let mut failed = false;
    for (i, name) in ["/system/bin/binder-server", "/system/bin/binder-client"]
        .iter()
        .enumerate()
    {
        let tid = process::axe_spawn("/System/axe/system/bin/linker64", name);
        if tid == 0 || tid == u32::MAX {
            failed = true;
            break;
        }
        tids[i] = tid;
    }
    for _ in 0..500 {
        if failed {
            break;
        }
        for tid in &mut tids {
            if *tid == 0 {
                continue;
            }
            let status = process::try_waitpid(*tid);
            if status != process::STILL_RUNNING {
                *tid = 0;
                failed |= status != 0;
            }
        }
        if tids == [0, 0] {
            process::exit(u32::from(failed));
        }
        process::sleep(20);
    }
    for tid in tids {
        if tid != 0 {
            process::kill(tid);
        }
    }
    println!("axe: Binder test failed or timed out");
    process::exit(1)
}

// Startup only reads small headers. APK signature checks belong to the Store.
fn check_runtime(report: bool, prefix: &str) -> bool {
    use anyos_std::fs::{File, Read};
    let mut ok = true;
    for path in libaxe::RUNTIME.into_iter().chain([
        "/System/axe/system/bin/axe-runtime",
        "/System/axe/system/lib64/libstdc++.so",
        "/System/axe/system/lib64/libsoundpool.so",
        "/System/axe/system/lib64/libbinder.so",
        "/System/axe/system/lib64/libhwui.so",
        "/System/axe/system/lib64/libframework-connectivity-tiramisu-jni.so",
    ]) {
        let ready = libaxe::probe(&anyos_std::format!("{}{}", prefix, path)) == Some(true);
        if report || !ready {
            println!(
                "{}  {}",
                path,
                if ready {
                    if cfg!(target_arch = "aarch64") { "ELF64 AArch64" } else { "ELF64 x86_64" }
                } else {
                    "missing or invalid ELF"
                }
            );
        }
        ok &= ready;
    }
    for path in [
        "/System/axe/system/framework/core-oj.jar",
        "/System/axe/system/framework/core-libart.jar",
        "/System/axe/system/framework/framework.jar",
        "/System/axe/system/framework/framework-res.apk",
    ] {
        let mut header = [0; 4];
        let ready = File::open(&anyos_std::format!("{}{}", prefix, path))
            .and_then(|mut file| file.read(&mut header))
            .is_ok_and(|n| n == 4 && header == *b"PK\x03\x04");
        if report || !ready {
            println!(
                "{}  {}",
                path,
                if ready {
                    "ZIP"
                } else {
                    "missing or invalid ZIP"
                }
            );
        }
        ok &= ready;
    }
    ok
}

fn main() {
    anyos_std::i18n::init();
    let mut buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = process::args(&mut buf);
    if raw.starts_with('/') || raw.starts_with("install-local ") {
        installer::show(raw.strip_prefix("install-local ").unwrap_or(raw));
        return;
    }
    if let Some(rest) = raw.strip_prefix("open-with ") {
        let (id, file) = rest.split_once(' ').unwrap_or((rest, ""));
        return store_command("open", id, Some(file));
    }
    let args = anyos_std::args::parse(raw, b"");
    match &args.positional[..args.pos_count] {
        ["remove-local", id] => {
            if let Err(message) = store::run("remove", id, None) {
                println!("axe: {}", message);
                process::exit(1)
            }
        }
        [action @ ("catalog" | "catalog-cache" | "refresh" | "update")] => store_command(action, "", None),
        [action @ ("install" | "open" | "remove"), package] => store_command(action, package, None),
        ["inspect", path] => match libaxe::inspect_file(path) {
            Ok(report) => println!(
                "{}\nSignature unverified. No APK installation or launch.",
                report
            ),
            Err(e) => {
                println!("axe: {}", e);
                process::exit(1)
            }
        },
        // A package below the runtime's own folder, for tests.
        // "arm64" runs that code of an app which also has some for this processor.
        ["window", name, arm64 @ ..] if arm64.is_empty() || *arm64 == ["arm64"] => {
            session::ARM64.store(!arm64.is_empty(), Ordering::Relaxed);
            if let Err(message) = session::run(name, "Android app", &anyos_std::format!("/opt/axe/apps/{name}.apk"), None, None) {
                println!("AXE_FAILED {}", message);
                installer::stopped(name, &message);
                process::exit(1)
            }
        }
        ["services"] => {
            if let Err(message) = services::show() {
                println!("AXE_FAILED {}", message);
                process::exit(1)
            }
        }
        // For the desktop and for launchers of apps.
        ["keep"] => keeper::run(false),
        ["keep", "login"] => keeper::run(true),
        ["wake", id] if repo::valid_id(id) => {
            if let Err(message) = wake::run(id) {
                println!("AXE_FAILED {}", message);
                process::exit(1)
            }
        }
        // In the background, after an installation and after signing in.
        ["compile"] => ahead::run(),
        // The switch in Settings.
        ["messages", answer @ ("on" | "off")] => {
            if let Err(message) = services::set_messages(*answer == "on") {
                println!("axe: {}", message);
                process::exit(1)
            }
        }
        ["play"] => play::start(libaxe::Sample::Orbit),
        ["sample"] => play::start(libaxe::Sample::Colors),
        [action @ ("prepare" | "prepare-install")] => {
            let prefix = if *action == "prepare-install" { "/mnt/target" } else { "" };
            let path = |name: &str| anyos_std::format!("{}{}", prefix, name);
            let apk = path(libaxe::ORBIT);
            // Warm and validate the small stock host and packaged native
            // library. The kernel repeats validation before every launch.
            // Avoid large allocations even if the system APK is corrupt.
            let mut info = [0; 7];
            if libaxe::probe(&path(libaxe::ACTIVITY)) != Some(true)
                || anyos_std::fs::stat(&apk, &mut info) != 0
                || info[1] > 256 * 1024
                || anyos_std::fs::read_to_vec(&apk).ok().and_then(|bytes| libaxe::Sample::Orbit.range(bytes)).is_none()
            {
                println!("axe: local NativeActivity runtime incomplete");
                process::exit(1)
            }
            println!("AXE: local NativeActivity runtime prepared");
            if anyos_std::fs::lstat("/System/axe/system/bin/axe-runtime", &mut info) == 0
                || anyos_std::fs::lstat("/System/axe/SHA256SUMS", &mut info) == 0
            {
                if !check_runtime(false, prefix) {
                    process::exit(1)
                }
                println!("AXE: local Android 14 ART runtime prepared");
            }
        }
        ["doctor"] => {
            println!("AXE alpha. Runtime ELF and ZIP headers only.");
            if !check_runtime(true, "") {
                process::exit(1)
            }
        }
        ["aegis", "window"] => play::aegis(false),
        ["aegis", "toast"] => play::aegis(true),
        ["check-app", id @ ("com.twofasapp" | "org.fossify.math" | "com.fsck.k9" | "org.schabi.newpipe" | "com.unciv.app")] =>
        {
            let Some(window) = process::axe_window(id) else {
                println!("axe: missing AXE system runtime");
                process::exit(1)
            };
            let status = process::waitpid(window.tid);
            if status == 0 {
                println!("AXE {} application and launcher constructors passed", id);
            } else {
                println!("AXE {} compatibility probe returned {}", id, status);
            }
            process::exit(status)
        }
        ["window-check"] => {
            for id in ["bad", "a..b", "a./b", "a.b c", "a.3"] {
                if let Some(window) = process::axe_window(id) {
                    process::kill(window.tid);
                    println!("axe: malformed package accepted");
                    process::exit(1)
                }
            }
            let Some(window) = process::axe_window("org.anyos.axe.unregistered") else {
                println!("axe: staged window runtime unavailable");
                process::exit(1)
            };
            if process::waitpid(window.tid) != 64 {
                println!("axe: unexpected runtime rejection status");
                process::exit(1)
            }
            println!("AXE_WINDOW_VALIDATION_OK");
        }
        ["aegis"] => {
            println!("AXE Aegis compatibility test (synthetic account only)");
            run("/System/axe/system/bin/linker64", "/system/bin/aegis-probe")
        }
        ["java"] => run("/System/axe/system/bin/linker64", "/system/bin/art-probe"),
        ["art"] => run(
            "/System/axe/system/bin/linker64",
            "/system/bin/dalvikvm64 -help",
        ),
        ["dex"] => run(
            "/System/axe/system/bin/linker64",
            "/system/bin/dexdump -c /system/framework/core-libart.jar",
        ),
        ["binder"] => binder_test(),
        ["linker"] => run("/System/axe/system/bin/linker64", "--help"),
        ["bionic"] => run(
            "/System/axe/system/bin/linker64",
            "/system/bin/bionic-probe",
        ),
        ["run", name] => {
            let Some(path) = libaxe::executable(name) else {
                println!("axe: invalid system executable name");
                process::exit(2)
            };
            run(&path, "")
        }
        _ => {
            println!(
                "Usage: axe install-local /PATH.apk | remove-local ID | catalog | catalog-cache | refresh | update | install ID | open ID | open-with ID /PATH | remove ID | check-app ID | prepare | doctor | inspect FILE.apk | linker | bionic | binder | dex | art | java | aegis [window|toast] | run NAME | play | sample"
            );
            process::exit(2)
        }
    }
}

fn store_command(action: &str, id: &str, file: Option<&str>) {
    if let Err(message) = store::run(action, id, file) {
        println!("axe: {}", message);
        // Started from the Dock or Applications there is no terminal to read.
        if action == "open" {
            installer::stopped(id, &message);
        }
        process::exit(1)
    }
}
