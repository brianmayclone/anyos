//! Settings runs this in a detached process. Only machine-readable status goes
//! to stdout. Never interpret a server-provided URL or run package scripts.
#![no_std]
#![no_main]

use alloc::{format, string::String, vec::Vec};
use anyos_std::{fs, json::Value, println, process};
use libdevices::{display, drivers, model, sight, windows, wireless};
use libtls::crypto;
mod release;
mod retired;
mod roots;
use release::{verify, KEY_BYTES};

anyos_std::entry!(main);

mod driver_folder;
mod driver_index;
mod driver_update;
mod package_file;
mod tried;
mod wifi_trial;
mod windows_update;
mod transaction;
use libupdate::manifest::{self, version};

const RELEASES: &str = "https://api.github.com/repos/brianmayclone/anyos/releases/latest";
const CURRENT: &str = env!("ANYOS_VERSION");
type Result<T> = core::result::Result<T, &'static str>;

/// Held while the stored drivers change. Only administrators can open it.
const DRIVERS: &str = "/System/Drivers/nt.lock";
/// Wait a moment until no other updater holds this file. The answer holds it
/// until it is dropped. A lock ends with its process, so none stays behind.
fn only_one(path: &str) -> Result<fs::File> {
    /// Rights for the owner only
    const MINE: u16 = 0xF00;
    if fs::lstat(path, &mut [0; 7]) != 0 {
        fs::write_bytes(path, b"").map_err(|_| "storage")?;
        if fs::chmod(path, MINE) != 0 {
            return Err("storage");
        }
    }
    for _ in 0..50 {
        if let Ok(file) = fs::File::open_with(path, fs::O_EXLOCK) {
            return Ok(file);
        }
        process::sleep(200);
    }
    Err("busy")
}

fn main() {
    if let Err(code) = run() {
        println!("UPDATE ERROR {}", code);
        process::exit(1);
    }
}

fn latest() -> Result<Option<String>> {
    if !libhttp_client::init() {
        return Err("network");
    }
    let body = libhttp_client::get(RELEASES);
    match libhttp_client::last_status() {
        404 => return Ok(None),
        200 => {}
        _ => return Err("network"),
    }
    let body = body.ok_or("network")?;
    let release = Value::parse(core::str::from_utf8(&body).map_err(|_| "manifest")?)
        .map_err(|_| "manifest")?;
    let tag = release["tag_name"]
        .as_str()
        .and_then(|s| s.strip_prefix('v'))
        .ok_or("manifest")?;
    version(tag)?;
    if release["draft"].as_bool() != Some(false) || release["prerelease"].as_bool() != Some(false) {
        return Err("manifest");
    }
    Ok(Some(String::from(tag)))
}

struct Source {
    base: String,
    online: bool,
}

impl Source {
    fn path(&self, ext: &str) -> String {
        format!("{}/anyos-x86_64.{}", self.base, ext)
    }
    fn get(&self, ext: &str, limit: usize) -> Result<Vec<u8>> {
        let path = self.path(ext);
        let b = if self.online {
            let b = libhttp_client::get(&path).ok_or("network")?;
            if libhttp_client::last_status() != 200 {
                return Err("network");
            }
            b
        } else {
            let mut stat = [0; 7];
            if fs::stat(&path, &mut stat) != 0 || stat[1] as usize > limit {
                return Err("manifest");
            }
            fs::read_to_vec(&path).map_err(|_| "storage")?
        };
        if b.is_empty() || b.len() > limit {
            return Err("manifest");
        }
        Ok(b)
    }
    fn verified(&self) -> Result<Vec<u8>> {
        let data = self.get("manifest", 2 * 1024 * 1024)?;
        let sig = self.get("sig", KEY_BYTES)?;
        verify(&data, &sig)?;
        Ok(data)
    }
}

fn run() -> Result<()> {
    let mut buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = process::args(&mut buf);
    let mut args = raw.split_ascii_whitespace();
    let action = args.next().unwrap_or("check");
    if action == "roots" {
        return roots::update();
    }
    if action == "retire" {
        return if process::getuid() == 0 { retired::remove() } else { Err("admin") };
    }
    if action == "windows-list" {
        return windows_update::list(args.next() == Some("new"));
    }
    if action == "wifi-trial" {
        return wifi_trial::run(args.next() == Some("resume"));
    }
    if matches!(action, "windows-driver" | "windows-install") {
        let address = args.next().filter(|s| s.len() == 7).ok_or("manifest")?;
        return match action {
            "windows-install" => windows_update::install(address, true),
            _ => windows_update::run(address),
        };
    }
    if matches!(action, "driver-add" | "driver-remove") {
        return driver_folder::run(raw);
    }
    if action.starts_with("driver-") {
        return driver_update::run(action, args);
    }
    let mut args = args.peekable();
    if action == "install-all" {
        // One question for all of it, so nothing here ends the rest.
        if process::getuid() != 0 {
            return Err("admin");
        }
        while let Some(address) = args.next_if(|s| s.as_bytes().get(2) == Some(&b':')) {
            println!("DRIVER NEXT");
            if let Err(code) = windows_update::install(address, false) {
                println!("UPDATE ERROR {}", code);
            }
        }
        if args.peek().is_none() {
            return Ok(());
        }
        println!("DRIVER NEXT");
    }
    let install = matches!(action, "install" | "install-all" | "install-local");
    if install && process::getuid() != 0 {
        return Err("admin");
    }
    let local = match action {
        "check" | "install" | "install-all" => None,
        "check-local" | "install-local" => Some(
            args.next()
                .filter(|s| s.starts_with('/') && s.len() <= 215)
                .ok_or("manifest")?,
        ),
        _ => return Err("manifest"),
    };
    let requested = if install {
        Some(args.next().ok_or("manifest")?)
    } else {
        None
    };
    if args.next().is_some() {
        return Err("manifest");
    }
    let release = if local.is_none() {
        let Some(tag) = latest()? else {
            println!("UPDATE NONE");
            return Ok(());
        };
        if version(&tag)? <= version(CURRENT)? {
            println!("UPDATE LATEST {}", tag);
            return Ok(());
        }
        Some(tag)
    } else {
        None
    };
    let src = match local {
        None => Source {
            base: format!(
                "https://github.com/brianmayclone/anyos/releases/download/v{}",
                release.as_deref().ok_or("manifest")?
            ),
            online: true,
        },
        Some(dir) => Source {
            base: String::from(dir),
            online: false,
        },
    };
    let data = src.verified()?;
    let plan = manifest::parse(&data)?;
    if release.as_deref().is_some_and(|s| s != plan.tag) || requested.is_some_and(|s| s != plan.tag)
    {
        return Err("manifest");
    }
    if version(plan.tag)? <= version(CURRENT)? {
        println!("UPDATE LATEST {}", plan.tag);
        return Ok(());
    }
    transaction::execute(&src, &plan, install)
}
