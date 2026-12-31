//! Strict, bounded release format shared with scripts/pack_update.py.
use alloc::{collections::BTreeSet, vec::Vec};

type Result<T> = core::result::Result<T, &'static str>;
const INVALID: &str = "manifest";
pub const KERNEL: &str = "/System/krnl64";
pub const EFI: &str = "/boot/System/kernel.bin";
pub const BIOS: &str = "/boot/System/krnl64";

/// Whether an update left the old kernel. `None`: it does not tell its version,
/// which kernels do only since this check exists.
pub fn kernel_is_older(kernel: Option<&str>, system: &str) -> bool {
    match (kernel.map(version), version(system)) {
        (_, Err(_)) | (Some(Err(_)), _) => false,
        (None, Ok(_)) => true,
        (Some(Ok(kernel)), Ok(system)) => kernel < system,
    }
}

/// The kernel this computer starts, `there` says which of `EFI`, `BIOS` and
/// `KERNEL` exist. The kernel mounts no boot volume that is damaged or holds
/// files of others. With UEFI it would start the old kernel again then.
pub fn kernel_path(uefi: bool, there: [bool; 3]) -> Result<&'static str> {
    match there {
        [true, ..] => Ok(EFI),
        _ if uefi => Err("boot"),
        [_, true, _] => Ok(BIOS),
        [.., true] => Ok(KERNEL),
        _ => Err("unsupported"),
    }
}

pub fn version(text: &str) -> Result<[u32; 3]> {
    let mut parts = text.split('.');
    let mut numbers = [0; 3];
    for n in &mut numbers {
        let s = parts.next().ok_or(INVALID)?;
        if (s.starts_with('0') && s.len() > 1) || !s.bytes().all(|c| c.is_ascii_digit()) {
            return Err(INVALID);
        }
        *n = s.parse().map_err(|_| INVALID)?;
    }
    if parts.next().is_some() {
        return Err(INVALID);
    }
    Ok(numbers)
}

fn allowed(path: &str) -> bool {
    if path.len() > 232
        || !path.starts_with('/')
        || !path
            .bytes()
            .all(|c| (32..=126).contains(&c) && c != b'\\' && c != b':')
    {
        return false;
    }
    if path[1..]
        .split('/')
        .any(|p| p.is_empty() || p.starts_with('.') || p.ends_with([' ', '.']))
    {
        return false;
    }
    let lower = path.to_ascii_lowercase();
    // Reserve sidecar names even in parent components: otherwise preparing
    // one change could overwrite a later change's staged file or backup.
    if lower
        .split('/')
        .any(|p| p.ends_with(".au-new") || p.ends_with(".au-old"))
    {
        return false;
    }
    let mut parts = lower[1..].split('/');
    match (parts.next(), parts.next()) {
        (Some("applications"), Some(_)) => true,
        (Some("libraries"), Some(name)) => name != "sources",
        (Some("system"), Some(name)) => match name {
            "etc" | "users" | "settings" | "var" | "sysdb" | "env" | "kernel.bin"
            | "kernel.new" | "kernel.bak" => false,
            "krnl64" => path == KERNEL,
            _ => true,
        },
        _ => false,
    }
}

pub struct FileEntry<'a> {
    pub path: &'a str,
    pub size: u32,
    pub offset: u32,
    pub hash: [u8; 32],
}

pub struct Manifest<'a> {
    pub tag: &'a str,
    pub size: u32,
    pub files: Vec<FileEntry<'a>>,
}

/// Hash, size and path, as in the manifest
fn entry(line: &str) -> Result<FileEntry<'_>> {
    let mut cols = line.split('\t');
    let hex = cols.next().ok_or(INVALID)?;
    let size: u32 = cols.next().ok_or(INVALID)?.parse().map_err(|_| INVALID)?;
    let path = cols.next().ok_or(INVALID)?;
    if cols.next().is_some() || !allowed(path) || hex.len() != 64 || !hex.is_ascii() {
        return Err(INVALID);
    }
    let mut hash = [0; 32];
    for (i, b) in hash.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).map_err(|_| INVALID)?;
    }
    Ok(FileEntry { path, size, offset: 0, hash })
}

/// Lines without the head of a manifest. A path can come more than once.
#[allow(dead_code)]
pub fn entries<'a>(lines: impl Iterator<Item = &'a str>) -> Result<Vec<FileEntry<'a>>> {
    lines.map(entry).collect()
}

pub fn parse(data: &[u8]) -> Result<Manifest<'_>> {
    let mut lines = core::str::from_utf8(data).map_err(|_| INVALID)?.lines();
    let mut h = lines.next().ok_or(INVALID)?.split('\t');
    if h.next() != Some("ANYOS-1") || h.next() != Some("x86_64") {
        return Err(INVALID);
    }
    let tag = h.next().ok_or(INVALID)?;
    version(tag)?;
    let size: u32 = h.next().ok_or(INVALID)?.parse().map_err(|_| INVALID)?;
    if h.next().is_some() || size == 0 || size > i32::MAX as u32 {
        return Err(INVALID);
    }
    let mut files = Vec::new();
    let mut paths = BTreeSet::new();
    let mut offset = 0u32;
    for line in lines {
        let mut file = entry(line)?;
        if !paths.insert(file.path.to_ascii_lowercase()) || files.len() >= 8192 {
            return Err(INVALID);
        }
        file.offset = offset;
        offset = offset.checked_add(file.size).ok_or(INVALID)?;
        files.push(file);
    }
    if offset != size
        || !files
            .last()
            .is_some_and(|f| f.path == KERNEL && f.size != 0)
    {
        return Err(INVALID);
    }
    Ok(Manifest { tag, size, files })
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;
    #[test]
    fn numeric_order() {
        assert!(version("1.10.0").unwrap() > version("1.9.9").unwrap());
        for v in ["v2.0.0", "1.+3.0", "01.03.4", "1.2", "1.0.1-dev", "1.2.3.4"] {
            assert!(version(v).is_err());
        }
    }
    #[test]
    fn avoid_user_state() {
        for p in [
            "/Users/A",
            "/System/USERS/a",
            "/System/etc/a",
            "/system/settings/x",
            "/System/sysdb/x",
            "/System/bin/../users/x",
            "/System//x",
            "/System/.update/x",
            "/boot/kernel.bin",
            "/System/bin/a\\b",
            "/Applications/A/./test",
            "/System/var/x",
            "/Libraries/sources/x",
            "/System/init.au-NEW",
            "/Applications/App.au-old/Info.conf",
        ] {
            assert!(!allowed(p), "{p}");
        }
        assert!(allowed("/Applications/Text Editor.app/Text Editor"));
    }
    #[test]
    fn a_computer_with_uefi_never_updates_another_kernel() {
        assert_eq!(kernel_path(true, [true, false, true]), Ok(EFI));
        assert_eq!(kernel_path(true, [false, true, true]), Err("boot"));
        assert_eq!(kernel_path(false, [true, true, true]), Ok(EFI));
        assert_eq!(kernel_path(false, [false, true, true]), Ok(BIOS));
        assert_eq!(kernel_path(false, [false, false, true]), Ok(KERNEL));
        assert_eq!(kernel_path(false, [false; 3]), Err("unsupported"));
    }
    #[test]
    fn a_kernel_that_stayed_is_noticed() {
        assert!(kernel_is_older(None, "0.7.1"));
        assert!(kernel_is_older(Some("0.6.8798"), "0.6.9000"));
        assert!(!kernel_is_older(Some("0.6.9000"), "0.6.9000"));
        assert!(!kernel_is_older(Some("0.6.9001"), "0.6.9000"));
        // Builds without a version
        assert!(!kernel_is_older(Some(""), "0.6.9000") && !kernel_is_older(None, "dev"));
    }
    #[test]
    fn verify_offsets_and_sizes() {
        let hash = "00".repeat(32);
        let s = format!("ANYOS-1\tx86_64\t1.2.3\t5\n{hash}\t2\t/System/a\n{hash}\t3\t{KERNEL}\n");
        let p = parse(s.as_bytes()).unwrap();
        assert_eq!(p.files[1].offset, 2);
        for bad in [
            s.replace("x86_64", "arm64"),
            s.replace("\t5\n", "\t6\n"),
            s.replace("/System/a", "/System/KRNL64"),
            s.replace("krnl64", "other"),
        ] {
            assert!(parse(bad.as_bytes()).is_err());
        }
    }
}
