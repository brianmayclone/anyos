//! What several programs know about AXE (alpha), the layer for Android apps.
//! All metadata of an APK is untrusted.
#![no_std]
extern crate alloc;
use alloc::{format, string::String, vec::Vec};
pub mod bundle;
pub mod files;
mod manifest;
mod source;
pub use source::{shared_icon, source, Source, SOURCES, UPSTREAM};
pub use manifest::{package as manifest_package, parse as manifest_info, ManifestInfo};
const LIMIT: usize = 32 * 1024 * 1024;
const MANIFEST_LIMIT: usize = 1024 * 1024;
/// Repository state belongs to the account that requested the operation.
/// Never fall back to a shared writable directory when home lookup fails.
#[cfg(target_os = "none")]
pub fn store_dir() -> Option<String> {
    use anyos_std::process;
    let uid = process::getuid();
    if uid == 0 {
        return Some("/System/axe/store".into());
    }
    let mut buffer = [0; 160];
    let len = process::gethomedir(uid, &mut buffer) as usize;
    let home = core::str::from_utf8(buffer.get(..len)?).ok()?.trim_end_matches('/');
    if !home.starts_with('/') || home[1..].split('/').any(|p| matches!(p, "" | "." | "..")) {
        return None;
    }
    Some(format!("{home}/.axe-store"))
}

/// What the user has said about messages for Android apps, see `messages`.
#[cfg(target_os = "none")]
pub fn messages_file() -> String {
    format!("/System/var/lxe/rootfs/home/axe-{}/com.google.android.gms/axe-messages", anyos_std::process::getuid())
}

/// Whether Android apps may get messages through Google. None if no app has
/// asked for them yet. The services that all Android apps share write this.
#[cfg(target_os = "none")]
pub fn messages() -> Option<bool> {
    Some(anyos_std::fs::read_to_vec(&messages_file()).ok()?.first() == Some(&b'1'))
}

#[cfg(target_os = "none")]
fn read(file: &mut anyos_std::fs::File, mut buf: &mut [u8]) -> Option<()> {
    use anyos_std::fs::Read;
    while !buf.is_empty() {
        let n = file.read(buf).ok()?;
        if n == 0 {
            return None;
        }
        buf = &mut buf[n..];
    }
    Some(())
}
#[cfg(target_os = "none")]
fn read_apk(path: &str) -> Result<Vec<u8>, &'static str> {
    if path.len() > 255 {
        return Err("Path too long");
    }
    let mut f = anyos_std::fs::File::open(path).map_err(|_| "Cannot open APK")?;
    let n = f.metadata().map_err(|_| "Cannot stat APK")?[1] as usize;
    if n > LIMIT {
        return Err("APK exceeds the 32 MiB inspection limit");
    }
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(n)
        .map_err(|_| "Insufficient memory")?;
    bytes.resize(n, 0);
    read(&mut f, &mut bytes).ok_or("Cannot read APK")?;
    Ok(bytes)
}

#[cfg(target_os = "none")]
pub fn inspect_file(path: &str) -> Result<String, &'static str> {
    inspect(read_apk(path)?)
}

pub fn inspect(bytes: Vec<u8>) -> Result<String, &'static str> {
    if bytes.len() > LIMIT {
        return Err("APK exceeds the 32 MiB inspection limit");
    }
    let zip = libzip::zip::ZipReader::parse(bytes).ok_or("Invalid ZIP")?;
    let (package, dex, libs) = metadata(&zip)?;
    Ok(format!(
        "Package {package}\nclasses.dex {}\nNative libraries {libs}",
        if dex { "listed" } else { "absent" }
    ))
}
fn metadata(zip: &libzip::zip::ZipReader) -> Result<(String, bool, &'static str), &'static str> {
    let mut manifest = None;
    let mut dex = false;
    let mut native = false;
    let mut x64 = false;
    for e in &zip.entries {
        match e.name.as_str() {
            "AndroidManifest.xml" => {
                if manifest.replace(e).is_some() {
                    return Err("Duplicate manifest");
                }
            }
            "classes.dex" => dex = true,
            name if name.starts_with("lib/") && name.ends_with(".so") => {
                native = true;
                x64 |= name.starts_with("lib/x86_64/");
            }
            _ => {}
        }
    }
    let e = manifest.ok_or("Missing AndroidManifest.xml")?;
    let size = e.uncompressed_size as usize;
    if size > MANIFEST_LIMIT {
        return Err("Manifest exceeds 1 MiB");
    }
    let start = e.data_offset as usize;
    let input = zip
        .data
        .get(start..start + e.compressed_size as usize)
        .ok_or("Truncated manifest")?;
    let output;
    let xml = match e.method {
        0 => input,
        8 => {
            output = libzip::inflate::inflate_with_limit(input, size)
                .ok_or("Bad compressed manifest")?;
            &output
        }
        _ => return Err("Unknown manifest compression"),
    };
    if xml.len() != size || libzip::crc32::crc32(xml) != e.crc32 {
        return Err("Manifest size or CRC mismatch");
    }
    let package = manifest::package(xml).ok_or("Invalid or unsupported binary manifest")?;
    let libs = if x64 {
        "x86_64 listed"
    } else if native {
        "no x86_64 listed"
    } else {
        "none listed"
    };
    Ok((package, dex, libs))
}
