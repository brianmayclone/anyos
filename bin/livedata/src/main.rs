//! Make the file in which anyOS from an installer medium keeps what the user
//! changes. The kernel finds it, see kernel/src/drivers/storage/live/place.rs
//! and docs/live-system.md.
#![no_std]
#![no_main]

use anyos_std::fs::{self, Write};
use anyos_std::{format, println, process, String};

anyos_std::entry!(main);

const NAME: &str = "anyos-live.img";
/// Tells the kernel that this file is meant for it and still empty
const MAGIC: &[u8] = b"ANYSTOR0";
const MIB: u64 = 1 << 20;
const MIN: u64 = 64 * MIB;
/// The kernel uses no more.
const MAX: u64 = 32 << 30;
/// What the volume should have left afterwards
const SPARE: u64 = 64 * MIB;

fn usage() {
    println!("livedata - Room for the changes of anyOS without installation");
    println!("");
    println!("Usage: livedata create VOLUME SIZE");
    println!("");
    println!("Makes {} in the main folder of VOLUME, for example", NAME);
    println!("  livedata create / 4G");
    println!("  livedata create /Volumes/disk1 512M");
    println!("");
    println!("The volume has to be exFAT. Start the computer from the installer medium");
    println!("and choose \"anyOS with saved data\". Delete the file to forget everything.");
}

fn main() {
    let mut buf = [0u8; process::ARGS_MAX];
    let tokens = anyos_std::args::tokenize(process::args(&mut buf));
    let mut tokens = tokens.iter().map(|token| token.as_str());
    let result = match (tokens.next(), tokens.next(), tokens.next(), tokens.next()) {
        (Some("create"), Some(volume), Some(size), None) => create(volume, size),
        (None | Some("--help" | "-h"), ..) => return usage(),
        _ => {
            usage();
            process::exit(1);
        }
    };
    if let Err(message) = result {
        println!("livedata: {}", message);
        process::exit(1);
    }
}

fn create(volume: &str, size: &str) -> Result<(), String> {
    // The kernel starts a system from this file, so it belongs to root alone.
    if process::getuid() != 0 {
        return Err("only the administrator can do this, try sudo".into());
    }
    let size = parse_size(size).ok_or("SIZE is a number with M or G, for example 4G")?;
    if !(MIN..=MAX).contains(&size) {
        return Err("SIZE can be 64M to 32G".into());
    }
    let volume = if volume == "/" { "" } else { volume.trim_end_matches('/') };
    if !is_exfat(volume) {
        return Err(format!("{}/ is not the main folder of an exFAT volume", volume));
    }
    let path = format!("{}/{}", volume, NAME);
    if exists(&path) {
        return Err(format!("{} exists already", path));
    }
    let free = fs::statfs(if volume.is_empty() { "/" } else { volume }).map_or(0, |stat| stat.free_bytes);
    if free < size + SPARE {
        return Err(format!("only {} MiB are free", free / MIB));
    }

    // Nobody else may get hold of the file while its rights are not set yet.
    let folder = format!("{}/.livedata-{}", volume, process::getpid());
    if fs::mkdir(&folder) != 0 {
        return Err(format!("cannot write to {}/", volume));
    }
    let part = format!("{}/{}", folder, NAME);
    let result = if fs::chmod_unix(&folder, 0o700) != 0 || !is_empty(&folder) {
        Err("cannot protect the new file".into())
    } else {
        fill(&part, size)
    };
    // The name may have been taken in the meantime. rename would replace it.
    let result = result.and_then(|_| {
        if exists(&path) || fs::rename(&part, &path) != 0 {
            return Err(format!("cannot create {}", path));
        }
        Ok(())
    });
    if result.is_err() {
        fs::unlink(&part);
    }
    fs::unlink(&folder);
    result?;
    fs::sync();
    println!("Created {} ({} MiB)", path, size / MIB);
    Ok(())
}

/// Zeros after the magic, so the file has all of its space from the beginning
fn fill(path: &str, size: u64) -> Result<(), String> {
    let failed = |_| String::from("the file could not be written completely");
    let mut file = fs::File::create(path).map_err(failed)?;
    if fs::chmod_unix(path, 0o600) != 0 {
        return Err("cannot protect the new file".into());
    }
    let mut piece = anyos_std::vec![0u8; MIB as usize];
    piece[..MAGIC.len()].copy_from_slice(MAGIC);
    let count = size / MIB;
    for i in 0..count {
        file.write_all(&piece).map_err(failed)?;
        piece[..MAGIC.len()].fill(0);
        if (i + 1) % 512 == 0 {
            println!("{} of {} MiB", i + 1, count);
        }
    }
    if !fs::fsync(file.fd() as i32) {
        return Err("the file could not be written completely".into());
    }
    file.finish().map_err(failed)
}

fn exists(path: &str) -> bool {
    fs::lstat(path, &mut [0; 7]) == 0
}

fn is_empty(folder: &str) -> bool {
    fs::read_dir(folder).is_ok_and(|mut entries| entries.all(|entry| matches!(entry.name.as_str(), "." | "..")))
}

fn is_exfat(volume: &str) -> bool {
    let mut buf = [0u8; 4096];
    let len = fs::list_mounts(&mut buf) as usize;
    let mounts = buf.get(..len).and_then(|list| core::str::from_utf8(list).ok()).unwrap_or("");
    let path = if volume.is_empty() { "/" } else { volume };
    mounts.lines().any(|line| {
        let mut parts = line.split('\t');
        parts.next() == Some(path) && parts.next() == Some("exfat")
    })
}

fn parse_size(text: &str) -> Option<u64> {
    let digits = text.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let unit = match &text[digits.len()..] {
        "M" | "m" | "MiB" => MIB,
        "G" | "g" | "GiB" => 1 << 30,
        _ => return None,
    };
    digits.parse::<u64>().ok()?.checked_mul(unit)
}
