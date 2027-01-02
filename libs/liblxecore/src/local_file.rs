//! Linux packages and programs that a user opens as a file.
#[cfg(not(feature = "host"))]
use crate::{config::LxeConfig, model::PackageInfo};
#[cfg(not(feature = "host"))]
use alloc::string::String;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Debian,
    Rpm,
    AppImage,
    Program,
    /// A program for a processor that this computer does not have
    Foreign,
    Other,
}

/// So much of the start of a file is needed.
pub const HEAD: usize = 64;

/// Strip only the final Debian package extension, preserving the path's case.
pub fn strip_deb_suffix(path: &str) -> Option<&str> {
    let (stem, extension) = path.rsplit_once('.')?;
    extension.eq_ignore_ascii_case("deb").then_some(stem)
}

pub fn kind(head: &[u8]) -> Kind {
    if head.starts_with(b"!<arch>\ndebian-binary") {
        return Kind::Debian;
    }
    if head.starts_with(&[0xed, 0xab, 0xee, 0xdb]) {
        return Kind::Rpm;
    }
    if !head.starts_with(b"\x7fELF") || head.len() < 20 {
        return Kind::Other;
    }
    // x86-64 and i386, both with the lowest byte first
    let ours = head[5] == 1 && matches!((head[4], head[18], head[19]), (2, 62, 0) | (1, 3, 0));
    match (ours, &head[8..10]) {
        (false, _) => Kind::Foreign,
        (_, b"AI") => Kind::AppImage,
        _ => Kind::Program,
    }
}

/// Whether a program opens windows. Its file names the libraries that it
/// needs. All others run in a terminal.
pub fn has_windows(program: &[u8]) -> bool {
    const LIBRARIES: [&[u8]; 9] =
        [b"libX11.so", b"libxcb.so", b"libgtk", b"libgdk", b"libQt", b"libSDL", b"libGL.so", b"libglfw", b"libwx_"];
    let mut rest = program;
    while let Some(at) = rest.windows(3).position(|w| w == b"lib") {
        rest = &rest[at..];
        if LIBRARIES.iter().any(|name| rest.starts_with(name)) {
            return true;
        }
        rest = &rest[3..];
    }
    false
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DebianFormat {
    Supported,
    UnsupportedCompression,
}

/// Check the archive boundaries before requesting Linux setup. Leave decoding
/// and package identity checks to the installer.
#[cfg(not(feature = "host"))]
pub fn debian_archive(path: &str) -> Option<DebianFormat> {
    use anyos_std::fs::{self, Read};
    let mut file = fs::File::open(path).ok()?;
    let [0, size, ..] = file.metadata().ok()? else { return None };
    let length = fs::full_size_fd(file.fd(), size);
    let mut read = |offset: u64, mut buf: &mut [u8]| -> Option<()> {
        if fs::lseek64(file.fd(), offset.try_into().ok()?, fs::SEEK_SET)? != offset {
            return None;
        }
        while !buf.is_empty() {
            let count = file.read(buf).ok()?;
            if count == 0 {
                return None;
            }
            buf = &mut buf[count..];
        }
        Some(())
    };
    debian_members(length, &mut read)
}

#[cfg(any(not(feature = "host"), test))]
fn debian_members(length: u64, mut read: impl FnMut(u64, &mut [u8]) -> Option<()>) -> Option<DebianFormat> {
    let mut magic = [0; 8];
    read(0, &mut magic)?;
    if &magic != b"!<arch>\n" {
        return None;
    }
    let mut offset = 8;
    let mut control = None;
    // Allow optional members without scanning an unbounded number of headers.
    for index in 0..64 {
        let mut header = [0; 60];
        read(offset, &mut header)?;
        let (name, size) = crate::vendor_archive::ar_header(&header)?;
        let end = offset.checked_add(60)?.checked_add(size as u64)?;
        if end > length || (index == 0 && name != "debian-binary") {
            return None;
        }
        match name {
            "debian-binary" => {
                // deb(5) allows new minor versions and additional lines.
                let mut prefix = [0; 32];
                let count = size.min(prefix.len());
                let line = &mut prefix[..count];
                read(offset + 60, line)?;
                let newline = line.iter().position(|&b| b == b'\n')?;
                let minor = line[..newline].strip_prefix(b"2.")?;
                if minor.is_empty() || !minor.iter().all(u8::is_ascii_digit) {
                    return None;
                }
            }
            "control.tar.gz" | "control.tar.xz" => control = (size != 0).then_some(DebianFormat::Supported),
            "control.tar.zst" | "control.tar" => {
                control = (size != 0).then_some(DebianFormat::UnsupportedCompression);
            }
            "data.tar.gz" | "data.tar.xz" if size != 0 => return control,
            "data.tar.zst" | "data.tar" | "data.tar.bz2" | "data.tar.lzma" if size != 0 => {
                control?;
                return Some(DebianFormat::UnsupportedCompression);
            }
            _ => {}
        }
        offset = end.checked_add((size & 1) as u64)?;
    }
    None
}

/// What a Debian package says about itself.
#[cfg(not(feature = "host"))]
pub fn package(config: &LxeConfig, path: &str) -> Result<PackageInfo, &'static str> {
    let data = crate::package::read_file(path, usize::MAX).ok_or("cannot read the file")?;
    crate::package::file_info(config, &data, path)
}

/// The installed version of a package.
#[cfg(not(feature = "host"))]
pub fn installed_version(config: &LxeConfig, package: &str) -> Option<String> {
    record(config, package)?.lines().find_map(|line| line.strip_prefix("Version: ")).map(String::from)
}

/// The application in `/Applications` that a package brought.
#[cfg(not(feature = "host"))]
pub fn application(config: &LxeConfig, package: &str) -> Option<String> {
    let text = record(config, package)?;
    text.lines()
        .filter_map(|line| line.strip_prefix("Path: usr/share/applications/"))
        .find_map(|entry| crate::desktop::bundle(entry))
}

/// Marks a file as a program and returns its Linux path. From other places than
/// the folders of the user it is copied into the Linux home folder first.
#[cfg(not(feature = "host"))]
pub fn take_in(config: &LxeConfig, path: &str) -> Result<String, &'static str> {
    use crate::{homes, rootfs};
    const FAILED: &str = "The program could not be copied into the Linux environment. Check the free space.";
    // It may contain neither quotes nor a way out.
    let name = path.rsplit('/').next().filter(|name| !matches!(*name, "" | "." | ".."));
    let name = name.filter(|name| !name.contains(|c: char| matches!(c, '"' | '\\') || c.is_control()));
    let name = name.ok_or("Rename the file. Its name contains signs that Linux programs cannot use.")?;
    let uid = anyos_std::process::getuid();
    // The service makes the folder when the first program of an account starts.
    if !homes::ready(config, uid) {
        let child = anyos_std::process::spawn("/System/bin/lxe", "lxe run --user /bin/true");
        if matches!(child, 0 | u32::MAX) || anyos_std::process::waitpid(child) != 0 || !homes::ready(config, uid) {
            return Err("The Linux home folder of this account is missing or other accounts can change it.");
        }
    }
    use anyos_std::user_dirs::linux;
    let own = anyos_std::user_dirs::account().and_then(|account| linux::shown(path, &account));
    if let Some(inside) = own {
        if inside.contains(|c: char| matches!(c, '"' | '\\') || c.is_control()) {
            return Err("Rename the folder. Its name contains signs that Linux programs cannot use.");
        }
        // Of the administrator, too: its Linux programs own these folders.
        return if anyos_std::fs::chmod(path, crate::posix::encode(0o755, false)) == 0 {
            Ok(inside)
        } else {
            Err("This file cannot be marked as a program.")
        };
    }
    let folder = alloc::format!("/home/lxe-{uid}/.local/share/anyos-opened");
    let inside = alloc::format!("{folder}/{name}");
    rootfs::ensure_dir_recursive(&alloc::format!("{}{folder}", config.rootfs));
    let copy = alloc::format!("{}{inside}", config.rootfs);
    if !rootfs::copy_file(path, &copy)
        || anyos_std::fs::chmod(&copy, crate::posix::encode(0o755, false)) != 0
    {
        let _ = anyos_std::fs::unlink(&copy);
        return Err(FAILED);
    }
    Ok(inside)
}

#[cfg(not(feature = "host"))]
fn record(config: &LxeConfig, package: &str) -> Option<String> {
    let path = crate::runtime::installed_package_path(config, package)?;
    anyos_std::fs::read_to_string(&path).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn elf(class: u8, machine: u8) -> [u8; HEAD] {
        let mut head = [0; HEAD];
        head[..6].copy_from_slice(&[0x7f, b'E', b'L', b'F', class, 1]);
        head[18] = machine;
        head
    }

    #[test]
    fn debian_members_require_complete_control_and_data() {
        let mut bytes = b"!<arch>\n".to_vec();
        let format = |archive: &[u8]| {
            debian_members(archive.len() as u64, |offset, buf| {
                let start = offset as usize;
                buf.copy_from_slice(archive.get(start..start + buf.len())?);
                Some(())
            })
        };
        let complete = |archive: &[u8]| format(archive) == Some(DebianFormat::Supported);
        for (name, size) in [("debian-binary", 4), ("control.tar.gz/", 3), ("data.tar.xz", 8)] {
            let header = format!("{name:<16}{:32}{size:<10}`\n", "");
            bytes.extend_from_slice(header.as_bytes());
            bytes.resize(bytes.len() + size + size % 2, 0);
        }
        for version in [b"\0\0\0\0", b"3.0\n", b"2.x\n", b"2.0 ", b"2.\n "] {
            bytes[68..72].copy_from_slice(version);
            assert!(!complete(&bytes));
        }
        bytes[68..72].copy_from_slice(b"2.1\n");
        assert!(complete(&bytes));
        bytes[68..72].copy_from_slice(b"2.0\n");
        assert!(complete(&bytes));
        for end in 0..bytes.len() {
            assert!(!complete(&bytes[..end]));
        }
        let mut unsupported = bytes.clone();
        let data = unsupported.len() - 68;
        unsupported[data..data + 12].copy_from_slice(b"data.tar.zst");
        assert_eq!(format(&unsupported), Some(DebianFormat::UnsupportedCompression));
        unsupported.pop();
        assert_eq!(format(&unsupported), None);
        bytes[72..87].copy_from_slice(b"control.tar.zst");
        assert_eq!(format(&bytes), Some(DebianFormat::UnsupportedCompression));
        bytes[66] = 0;
        assert_eq!(format(&bytes), None);
    }

    #[test]
    fn debian_suffix_preserves_the_original_stem() {
        for ext in ["deb", "DEB", "Deb", "dEb"] {
            let path = format!("/My Apps/Example_1.2_amd64.{ext}");
            assert_eq!(strip_deb_suffix(&path), Some("/My Apps/Example_1.2_amd64"));
        }
        for path in ["example.deb.part", "example.debian", "dir.DEB/file", "deb"] {
            assert_eq!(strip_deb_suffix(path), None);
        }
    }

    #[test]
    fn files_by_content() {
        assert_eq!(kind(b"!<arch>\ndebian-binary   1410122664"), Kind::Debian);
        assert_eq!(kind(b"!<arch>\nlibrary.o/"), Kind::Other);
        assert_eq!(kind(&[0xed, 0xab, 0xee, 0xdb, 3, 0]), Kind::Rpm);
        assert_eq!((kind(&elf(2, 62)), kind(&elf(1, 3))), (Kind::Program, Kind::Program));
        assert_eq!((kind(&elf(2, 183)), kind(&elf(1, 40))), (Kind::Foreign, Kind::Foreign));
        let mut image = elf(2, 62);
        image[8..11].copy_from_slice(b"AI\x02");
        assert_eq!(kind(&image), Kind::AppImage);
        assert_eq!((kind(b"\x7fELF"), kind(b"")), (Kind::Other, Kind::Other));
    }

    #[test]
    fn programs_with_windows() {
        assert!(has_windows(b"\0libc.so.6\0libX11.so.6\0"));
        assert!(has_windows(b"\0liblibgtk-3.so.0\0"));
        assert!(!has_windows(b"\0libc.so.6\0libm.so.6\0lib"));
        assert!(!has_windows(b""));
    }
}
