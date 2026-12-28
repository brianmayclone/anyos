//! Native Windows programs only. Desktop opens stay literal, even for
//! paths with spaces, while the terminal passes the command tail on intact.
use super::*;

const SETUP: &str = "WXE could not prepare drive C: and the Windows ARM64 libraries.";
const TRANSLATOR: &str = "This x86/x64 Windows program needs a translator on ARM64. Please use its Windows ARM64 version.";
/// Runs programs for x64. Not every system has it.
const X64_START: &str = "/System/Library/WXE/translator/x64start.exe";

fn prepare(config: &WxeConfig) -> Result<(), &'static str> {
    if config.is_stock() && process::wxe_prepared() == 1 {
        wait_for_start(true);
    }
    wait_for_registry();
    if let Some(message) = crate::registry_store::trouble() {
        return Err(message);
    }
    if !crate::rootfs::runtime_unchanged(config) {
        let _approval = maintenance(config, false);
        if !crate::rootfs::ensure_rootfs_layout(config) {
            return Err(SETUP);
        }
    }
    Ok(())
}

pub(super) fn execute(
    config: &WxeConfig, path: &str, arguments: &str, status: bool,
) -> Result<u32, &'static str> {
    // Diagnose foreign images before doing any first-run maintenance.
    let pe = inspect_file(path)?;
    // The kernel decides which x64 programs can run, see docs/arm64/translated-loader.md.
    let translated = pe.machine == 0x8664 && fs::stat(X64_START, &mut [0u32; 7]) == 0;
    if matches!(pe.machine, 0x014c | 0x8664) && !translated {
        return Err(TRANSLATOR);
    }
    if !translated && !pe.launchable_tier0() {
        return Err("WXE requires a Windows ARM64 PE32+ console or GUI executable.");
    }
    prepare(config)?;
    crate::environment::publish(&config.drive_c);
    let tid = process::wxe_spawn(path, arguments);
    if tid == 0 || tid == u32::MAX {
        return Err(if translated { TRANSLATOR } else { "WXE could not start this ARM64 program. Check its imports and DLLs." });
    }
    let code = process::waitpid(tid);
    if status || fs::isatty(1) == 1 {
        println!("wxe run: process {} exited with {}", tid, code);
    }
    Ok(reported(code))
}

// Used by shared CLI helpers.
pub fn launch(path: &str, args: &[&str]) -> Option<u32> {
    execute(&WxeConfig::load(), path, &join_args(args), false).ok()
}

fn document(config: &WxeConfig, path: &str) -> Result<u32, &'static str> {
    if !path.starts_with('/') || path.len() > 255 || path.contains(['"', '\0', '\r', '\n']) {
        return Err("WXE cannot open this file name.");
    }
    match path.rsplit_once('.').map(|(_, ext)| ext) {
        Some(ext) if ext.eq_ignore_ascii_case("exe") => execute(config, path, "", false),
        Some(ext) if ext.eq_ignore_ascii_case("lnk") => open_link(config, path, None).map(|_| 0),
        _ => Err("WXE on ARM64 opens Windows ARM64 programs and their shortcuts."),
    }
}

pub fn open_document(path: &str) -> Result<(), &'static str> {
    document(&WxeConfig::load(), path).map(|_| ())
}

fn shortcut(config: &WxeConfig, text: &str) -> Result<u32, &'static str> {
    let lower = text.to_ascii_lowercase();
    let (name, file) = match lower.find(".lnk /") {
        Some(at) => (&text[..at + 4], Some(&text[at + 5..])),
        None => (text, None),
    };
    if name.contains("..") || text.contains(['"', '\0', '\r', '\n'])
        || !lower[..name.len()].ends_with(".lnk")
    {
        return Err("Invalid Windows shortcut.");
    }
    open_link(config, &join_native(&config.drive_c, name), file).map(|_| 0)
}

fn split(text: &str) -> (&str, &str) {
    text.split_once(char::is_whitespace).map_or((text, ""), |(word, tail)| (word, tail.trim_start()))
}

fn command(raw: &str) -> Result<u32, &'static str> {
    if raw == "--prepare-system" {
        if process::getuid() != 0 || !anyos_std::authorization::Action::WindowsRuntime.allowed() {
            return Err("Windows runtime setup requires system access.");
        }
        let stock = WxeConfig::defaults();
        process::wxe_begin_preparing();
        let ready = crate::rootfs::runtime_ready(&stock) || crate::rootfs::ensure_rootfs_layout(&stock);
        process::wxe_finish_preparing();
        if !ready {
            return Err(SETUP);
        }
        crate::config::register();
        println!("wxe: offline runtime ready");
        return Ok(0);
    }
    let config = WxeConfig::load();
    if raw.starts_with('/') {
        return document(&config, raw);
    }
    let (cmd, rest) = split(raw);
    let mut status = false;
    let mut text = match cmd {
        "" | "-h" | "--help" | "help" => {
            println!("wxe [run [--status]] <Windows ARM64 program.exe> [arguments]");
            println!("wxe inspect <program.exe> | setup | status");
            return Ok(0);
        }
        "status" => {
            let ready = crate::rootfs::runtime_ready(&config);
            println!("wxe: ARM64 runtime ready={} drive C: {}", ready, config.drive_c);
            return Ok(u32::from(!ready));
        }
        "setup" => return prepare(&config).map(|_| 0),
        "link" => return shortcut(&config, rest),
        "inspect" => {
            let path = program_path(&config, rest.trim_matches('"'));
            let info = inspect_file(&path)?;
            print!("{}", crate::pe::describe(Ok(info)));
            return Ok(0);
        }
        "run" => rest,
        // A request for an unavailable helper must never resolve to a file
        // in the caller's working directory, especially during installation.
        other if other.starts_with("--") => return Err("Unsupported WXE option on ARM64."),
        _ => raw,
    };
    if cmd == "run" && split(text).0 == "--status" {
        status = true;
        text = split(text).1;
    }
    let (path, args) = if cmd == "run" && split(text).0 == "--" {
        let rest = split(text).1;
        let (file, args) = rest.split_once(" -- ").unwrap_or((rest, ""));
        (file.trim().trim_matches('"'), args)
    } else if text.starts_with('"') {
        quoted_program(text, Some(text)).ok_or("Invalid quoted Windows program path.")?
    } else {
        split(text)
    };
    if path.is_empty() {
        return Err("Missing Windows program path.");
    }
    execute(&config, &program_path(&config, path), args, status)
}

pub fn run_cli(raw: &str) {
    match command(raw) {
        Ok(code) => process::exit(code),
        Err(message) => {
            if raw.starts_with('/') || raw.starts_with("link ") {
                show_error(message);
            } else {
                println!("wxe: {}", message);
            }
            process::exit(1);
        }
    }
}
