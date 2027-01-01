//! Download to a fresh temporary file in the caller's private directory.
//! Read the complete saved stream back before publishing it without replacement.
use crate::{microsoft, store_http, Installer};
use alloc::{format, vec};
use anyos_std::fs;
use libtls::crypto::sha256::Sha256;

// Microsoft also publishes extensionless cache objects. Match the entire
// cache key to the catalog digest. The local filename still needs its suffix.
fn cached_package(url: &str, digest: &str) -> bool {
    fn guid(value: &str) -> bool {
        value.len() == 36
            && value.bytes().enumerate().all(|(n, b)| match n {
                8 | 13 | 18 | 23 => b == b'-',
                _ => b.is_ascii_hexdigit(),
            })
    }

    let Some(key) =
        url.strip_prefix("https://cdn.storeedgefd.dsx.mp.microsoft.com/eus2/cachedpackages/")
    else {
        return false;
    };
    if let Some((id, hash)) = key.split_once('_') {
        return guid(id) && hash.eq_ignore_ascii_case(digest);
    }
    let mut parts = key.split('/');
    let (Some(bucket), Some(id), Some(hash), Some("file"), None) = (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) else {
        return false;
    };
    !bucket.is_empty()
        && bucket.bytes().all(|b| b.is_ascii_digit())
        && guid(id)
        && hash.eq_ignore_ascii_case(digest)
}

pub fn valid_installer(i: &Installer) -> bool {
    let extension = match i.kind.as_str() {
        "msi" => ".msi",
        "exe" | "inno" | "nullsoft" => ".exe",
        _ => return false,
    };
    microsoft::https(&i.url).is_some()
        && i.sha256.len() == 64
        && i.sha256.bytes().all(|c| c.is_ascii_hexdigit())
        && (i.url.to_ascii_lowercase().ends_with(extension) || cached_package(&i.url, &i.sha256))
        && matches!(i.arch.as_str(), "x64" | "x86")
        && matches!(i.scope.as_str(), "user" | "machine" | "unknown")
        && i.locale.len() <= 35
        && (i.locale.is_empty()
            || i.locale.split('-').all(|s| {
                !s.is_empty() && s.len() <= 8 && s.bytes().all(|c| c.is_ascii_alphanumeric())
            }))
        && setup_flags(i).is_some()
}

/// The catalog and the launcher must agree on each installer type. Always
/// generate the arguments from literals, even when the manifest looks valid.
pub(crate) fn setup_flags(i: &Installer) -> Option<&'static str> {
    Some(match (i.kind.as_str(), i.silent.as_str()) {
        ("msi", "" | "/qn" | "/qn /norestart" | "/quiet" | "/quiet /norestart") => "/qn /norestart",
        ("nullsoft", "" | "/S") | ("exe", "/S") => "/S",
        ("inno", "" | "/VERYSILENT") | ("exe", "/VERYSILENT") => "/VERYSILENT /NORESTART",
        ("inno" | "exe", "/SILENT") => "/SILENT /NORESTART",
        ("inno" | "exe", "/VERYSILENT /SP-") => "/VERYSILENT /SP- /NORESTART",
        ("exe", "/quiet" | "/quiet /norestart") => "/quiet /norestart",
        ("exe", "") => "",
        _ => return None,
    })
}

/// Verify an existing private file, including bytes after the installer payload.
pub(crate) fn verified(path: &str, expected: &str, size: usize) -> bool {
    verify_file(path, expected, size, &[]).is_ok()
}

fn verify_file(path: &str, expected: &str, size: usize, prefix: &[u8]) -> Result<(), &'static str> {
    const MISMATCH: &str = "Installer checksum mismatch";
    let mut header_ok = size >= prefix.len();
    if expected.len() != 64
        || !expected.bytes().all(|c| c.is_ascii_hexdigit())
        || size == 0
        || size > store_http::MAX_FILE
        || path.contains('\0')
    {
        return Err(MISMATCH);
    }
    let fd = fs::open(path, 0);
    if fd == u32::MAX {
        return Err(MISMATCH);
    }
    let mut sha = Sha256::new();
    let mut buf = vec![0; 64 * 1024];
    let mut read = 0;
    let ok = loop {
        let n = fs::read(fd, &mut buf) as usize;
        if n > buf.len() || read + n > size {
            break false;
        }
        if n == 0 {
            break read == size && read != 0;
        }
        if read < prefix.len() {
            let count = n.min(prefix.len() - read);
            header_ok &= buf[..count] == prefix[read..read + count];
        }
        sha.update(&buf[..n]);
        read += n;
    };
    fs::close(fd);
    if !ok
        || !sha
            .finalize()
            .iter()
            .enumerate()
            .all(|(j, b)| u8::from_str_radix(&expected[j * 2..j * 2 + 2], 16) == Ok(*b))
    {
        return Err(MISMATCH);
    }
    if !header_ok {
        return Err("Invalid installer");
    }
    Ok(())
}

#[cfg(feature = "host")]
fn publish(temp: &str, path: &str) -> bool {
    std::fs::hard_link(temp, path).is_ok()
}
#[cfg(not(feature = "host"))]
fn publish(temp: &str, path: &str) -> bool {
    fs::rename_new(temp, path).is_ok()
}

fn write_all(mut bytes: &[u8], mut write: impl FnMut(&[u8]) -> u32) -> bool {
    while !bytes.is_empty() {
        let n = write(bytes) as usize;
        if n == 0 || n > bytes.len() {
            return false;
        }
        bytes = &bytes[n..];
    }
    true
}

type Sink<'a> = dyn FnMut(&[u8], Option<u64>) -> bool + 'a;

fn save(
    i: &Installer,
    path: &str,
    progress: fn(u32, u32),
    fetch: impl FnOnce(&mut Sink<'_>) -> bool,
) -> Result<(), &'static str> {
    if !valid_installer(i) {
        return Err("Invalid installer");
    }
    let suffix = if i.kind == "msi" { ".msi" } else { ".exe" };
    if !path.starts_with('/')
        || path.len() > 960
        || path.contains('\\')
        || path.chars().any(char::is_control)
        || path[1..].split('/').any(|s| matches!(s, "" | "." | ".."))
        || !path.to_ascii_lowercase().ends_with(suffix)
        || fs::lstat(path, &mut [0; 7]) == 0
    {
        return Err("Invalid or occupied installer path");
    }
    let mut salt = [0; 8];
    #[cfg(feature = "host")]
    let random = anyos_std::sys::random(&mut salt) == 8;
    #[cfg(not(feature = "host"))]
    let random = anyos_std::sys::random_strong(&mut salt);
    if !random {
        return Err("Cannot allocate download name");
    }
    let temp = format!("{path}.{:016x}.part", u64::from_le_bytes(salt));
    if fs::lstat(&temp, &mut [0; 7]) == 0 {
        return Err("Temporary file already exists");
    }
    let fd = fs::open(&temp, fs::O_CREATE | fs::O_WRITE);
    if fd == u32::MAX {
        return Err("Cannot create download");
    }
    let mut written = 0;
    let mut io_error = false;
    let fetched = fetch(&mut |part, total| {
        if part.len() > store_http::MAX_FILE - written {
            return false;
        }
        if !write_all(part, |bytes| fs::write(fd, bytes)) {
            io_error = true;
            return false;
        }
        written += part.len();
        progress(written as u32, total.unwrap_or(0) as u32);
        true
    });
    let flushed = fetched && fs::fsync(fd as i32);
    let closed = fs::close(fd) == 0;
    // Extensionless cache URLs supply no file type. Require the DOS
    // executable or compound document header before publishing.
    let prefix: &[u8] = if !cached_package(&i.url, &i.sha256) {
        &[]
    } else if i.kind == "msi" {
        b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1"
    } else {
        b"MZ"
    };
    let result = if io_error || !closed || (fetched && !flushed) {
        Err("Cannot save download")
    } else if !fetched {
        Err("Download failed")
    } else if let Err(error) = verify_file(&temp, &i.sha256, written, prefix) {
        Err(error)
    } else if !publish(&temp, path) {
        Err("Cannot publish download")
    } else {
        Ok(())
    };
    if cfg!(feature = "host") || result.is_err() {
        fs::unlink(&temp);
    }
    result
}

/// Supply a fresh absolute .exe or .msi path inside a private directory.
/// Progress reports bytes written and expected (zero if unknown). Only Ok
/// signals that the verified file is ready. Remove it after the installer exits.
pub fn download(i: &Installer, path: &str, progress: fn(u32, u32)) -> Result<(), &'static str> {
    save(i, path, progress, |sink| store_http::download(&i.url, sink))
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;
    #[test]
    fn verify_complete_file_before_publishing() {
        let mut i = crate::bundled().remove(0).installer.unwrap();
        i.sha256 = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into();
        let dir = std::env::temp_dir().join(format!("anyos-msstore-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("file.exe");
        let p = path.to_str().unwrap();
        for bad in [&b"ab"[..], b"abcd", b"abd", b""] {
            assert!(save(&i, p, |_, _| {}, |put| put(bad, None)).is_err());
            assert_eq!(dir.read_dir().unwrap().count(), 0);
        }
        assert!(save(
            &i,
            p,
            |_, _| {},
            |put| {
                put(b"abc", None);
                false
            }
        )
        .is_err());
        assert!(!path.exists());
        save(
            &i,
            p,
            |_, _| {},
            |put| put(b"a", Some(3)) && put(b"bc", Some(3)),
        )
        .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"abc");
        assert!(save(&i, p, |_, _| {}, |_| panic!("file occupied")).is_err());
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}

#[cfg(all(test, feature = "host"))]
mod tests_extra;
