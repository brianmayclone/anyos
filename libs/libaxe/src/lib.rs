//! Experimental AXE diagnostics. All APK metadata is untrusted.
#![no_std]
extern crate alloc;
use alloc::{format, string::String, vec::Vec};
mod manifest;
mod source;
pub use source::{shared_icon, source, Source, SOURCES, UPSTREAM};
pub use manifest::{package as manifest_package, parse as manifest_info, ManifestInfo};
const LIMIT: usize = 32 * 1024 * 1024;
const MANIFEST_LIMIT: usize = 1024 * 1024;
pub const RUNTIME: [&str; 3] = [
    "/System/axe/system/bin/linker64",
    "/System/axe/system/lib64/libc.so",
    "/System/axe/system/lib64/libart.so",
];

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

pub fn executable(name: &str) -> Option<String> {
    if name.is_empty()
        || name.len() > 120
        || name.starts_with('.')
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
    {
        return None;
    }
    Some(format!("/System/axe/system/bin/{name}"))
}

fn shared_header(data: &[u8], machine: u8) -> bool {
    data.len() >= 64
        && data.starts_with(b"\x7fELF\x02\x01\x01")
        && data[16..24] == [3, 0, machine, 0, 1, 0, 0, 0]
        && data[52..54] == [64, 0]
}

pub fn x86_64_shared_header(data: &[u8]) -> bool {
    shared_header(data, 62) // EM_X86_64
}

pub fn arm64_shared_header(data: &[u8]) -> bool {
    shared_header(data, 183) // EM_AARCH64
}

// Both 64-bit Android runtimes use linker64 and lib64. Check the ELF itself.
#[cfg(target_arch = "aarch64")]
pub use arm64_shared_header as native_shared_header;
#[cfg(not(target_arch = "aarch64"))]
pub use x86_64_shared_header as native_shared_header;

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
pub fn probe(path: &str) -> Option<bool> {
    let mut f = anyos_std::fs::File::open(path).ok()?;
    let mut h = [0; 64];
    Some(read(&mut f, &mut h).is_some() && native_shared_header(&h))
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

pub const ACTIVITY: &str = "/System/axe/system/bin/activity";
pub const ORBIT: &str = "/System/axe/system/app/Orbit/Orbit.apk";

#[cfg(target_os = "none")]
pub fn inspect_file(path: &str) -> Result<String, &'static str> {
    inspect(read_apk(path)?)
}

#[derive(Clone, Copy)]
pub enum Sample {
    Orbit,
    Colors,
}
impl Sample {
    pub fn name(self) -> &'static str {
        match self {
            Self::Orbit => "Orbit",
            Self::Colors => "Colors",
        }
    }
    #[cfg(target_os = "none")]
    pub fn library(self) -> Option<(u32, u32)> {
        let path = match self {
            Self::Orbit => ORBIT,
            Self::Colors => "/System/axe/system/app/Colors/Colors.apk",
        };
        self.range(read_apk(path).ok()?)
    }

    /// The kernel independently validates the fixed system path and ZIP member.
    pub fn range(self, data: Vec<u8>) -> Option<(u32, u32)> {
        #[cfg(target_arch = "aarch64")]
        let (name, id) = match self {
            Self::Orbit => ("lib/arm64-v8a/liborbit.so", "org.anyos.axe.orbit"),
            Self::Colors => ("lib/arm64-v8a/libcolors.so", "org.anyos.axe.colors"),
        };
        #[cfg(not(target_arch = "aarch64"))]
        let (name, id) = match self {
            Self::Orbit => ("lib/x86_64/liborbit.so", "org.anyos.axe.orbit"),
            Self::Colors => ("lib/x86_64/libcolors.so", "org.anyos.axe.colors"),
        };
        if data.len() > LIMIT {
            return None;
        }
        let zip = libzip::zip::ZipReader::parse(data)?;

        let mut entries = zip.entries.iter().filter(|e| e.name == name);
        let e = entries.next()?;
        if entries.next().is_some() || e.method != 0 || e.compressed_size != e.uncompressed_size {
            return None;
        }
        let h = zip.data.get(e.local_header_offset as usize..)?;
        if h.get(..4)? != b"PK\x03\x04"
            || h.get(6..10)? != [0; 4]
            || h.get(14..18)? != e.crc32.to_le_bytes()
            || h.get(18..22)? != e.compressed_size.to_le_bytes()
            || h.get(22..26)? != e.uncompressed_size.to_le_bytes()
            || h.get(26..28)? != (name.len() as u16).to_le_bytes()
            || h.get(30..30 + name.len())? != name.as_bytes()
        {
            return None;
        }
        let off = e.data_offset as usize;
        let bytes = zip.data.get(off..off + e.uncompressed_size as usize)?;
        if !native_shared_header(bytes) || libzip::crc32::crc32(bytes) != e.crc32 {
            return None;
        }
        let location = (e.data_offset, e.uncompressed_size);
        let package = metadata(&zip).ok()?.0;
        (package == id).then_some(location)
    }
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
    #[cfg(target_arch = "aarch64")]
    let mut arm64 = false;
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
                #[cfg(target_arch = "aarch64")]
                {
                    arm64 |= name.starts_with("lib/arm64-v8a/");
                }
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
    #[cfg(target_arch = "aarch64")]
    let libs = match (arm64, x64, native) {
        (true, true, _) => "arm64-v8a and x86_64 listed",
        (true, false, _) => "arm64-v8a listed",
        (false, true, _) => "x86_64 listed, no arm64-v8a listed",
        (false, false, true) => "no arm64-v8a listed",
        _ => "none listed",
    };
    #[cfg(not(target_arch = "aarch64"))]
    let libs = if x64 {
        "x86_64 listed"
    } else if native {
        "no x86_64 listed"
    } else {
        "none listed"
    };
    Ok((package, dex, libs))
}
