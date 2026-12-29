//! Writing files so that a crash or a power cut costs nothing: the old
//! content stays until the new one is complete on the disk.

use alloc::format;
use alloc::string::String;

/// Put `data` in the place of the file. `private` files are read by their
/// owner only, from the first byte on.
#[cfg(target_os = "none")]
pub fn replace(path: &str, data: &[u8], private: bool) -> bool {
    use anyos_std::fs;
    let new = format!("{}.new", path);
    // What an interrupted attempt left behind may have other rights.
    fs::unlink(&new);
    if private && (fs::write_bytes(&new, &[]).is_err() || fs::chmod_unix(&new, 0o600) != 0) {
        anyos_std::println!("forger: {} could not be kept private", path);
        fs::unlink(&new);
        return false;
    }
    let written = fs::write_bytes(&new, data).is_ok();
    // An emptied file may come back after a power cut, that does no harm.
    if written && !data.is_empty() {
        let file = fs::open(&new, 0);
        if file != u32::MAX {
            fs::fsync(file as i32);
            fs::close(file);
        }
    }
    if !written || fs::rename(&new, path) != 0 {
        anyos_std::println!("forger: could not write {}", path);
        fs::unlink(&new);
        return false;
    }
    true
}

/// The layers below other systems replace files as a whole by themselves.
#[cfg(not(target_os = "none"))]
pub fn replace(path: &str, data: &[u8], private: bool) -> bool {
    #[cfg(feature = "native")]
    if private {
        let there = anyos_std::fs::read_to_vec(path).is_ok() || anyos_std::fs::write_bytes(path, &[]).is_ok();
        if !there || anyos_std::fs::chmod_unix(path, 0o600) != 0 {
            return false;
        }
        let done = anyos_std::fs::write_bytes(path, data).is_ok();
        return anyos_std::fs::chmod_unix(path, 0o600) == 0 && done;
    }
    let _ = private;
    anyos_std::fs::write_bytes(path, data).is_ok()
}

pub fn read(path: &str) -> Option<String> {
    anyos_std::fs::read_to_string(path).ok()
}

/// Only a missing file permits a new first copy. A failed read must not replace it.
pub fn read_optional(path: &str) -> Result<Option<String>, ()> {
    use anyos_std::fs;
    #[cfg(target_os = "none")]
    {
        let mut info = [0; 7];
        match fs::lstat_result(path, &mut info) {
            Err(anyos_std::error::Error::NotFound) => Ok(None),
            Ok(0) if info[0] == 0 && info[2] & 1 == 0 => fs::read_to_string(path).map(Some).map_err(|_| ()),
            _ => Err(()),
        }
    }
    #[cfg(not(target_os = "none"))]
    {
        extern crate std;
        match fs::read_to_string(path) {
            Ok(text) => Ok(Some(text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(()),
        }
    }
}

/// Delete a file, or a folder without content. True if nothing is there
/// afterwards, so a second try after a failure goes on where the first ended.
pub fn remove(path: &str) -> bool {
    anyos_std::fs::unlink(path) == 0 || anyos_std::fs::stat(path, &mut [0; 7]) != 0
}
