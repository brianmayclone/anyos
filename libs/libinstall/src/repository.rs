//! Shared system catalog and status-only refresh protocol.
use crate::catalog::{acceptable, MAX_BYTES};
use alloc::string::String;
use anyos_std::{error::Error, fs};

pub const CHANNEL: &str = "apkg.refresh";
pub const REFRESH: u32 = 1;
pub const RESULT: u32 = 2;
pub const TIMEOUT_MS: u32 = 30_000;

pub const DIRECTORY: &str = "/System/var/apkg";
pub const INDEX: &str = "/System/var/apkg/index.json";
const BUNDLED: &str = "/System/etc/apkg/index.json";

#[cfg(target_arch = "aarch64")]
pub const ARCH: &str = "aarch64";
#[cfg(not(target_arch = "aarch64"))]
pub const ARCH: &str = "x86_64";

/// The directory itself and its files must not be links or writable by others.
pub fn protected(path: &str, directory: bool) -> Result<u32, Error> {
    let mut st = [0; 7];
    fs::lstat_result(path, &mut st)?;
    if st[0] != u32::from(directory) || st[2] & 1 != 0 || st[3] != 0 || st[5] & 0xee != 0 {
        return Err(Error::PermissionDenied);
    }
    Ok(st[1])
}

pub fn read() -> Result<String, Error> {
    let bundled = fs::read_to_string(BUNDLED)?;
    match protected(DIRECTORY, true).and_then(|_| protected(INDEX, false)) {
        Err(Error::NotFound) => return Ok(bundled),
        Err(e) => return Err(e),
        Ok(size) if size as usize > MAX_BYTES => return Err(Error::InvalidInput),
        Ok(_) => {}
    }
    let live = fs::read_to_string(INDEX)?;
    // An OS upgrade may have installed a more recent bundled catalog.
    if acceptable(bundled.as_bytes(), live.as_bytes(), ARCH, 0) {
        Ok(live)
    } else if acceptable(live.as_bytes(), bundled.as_bytes(), ARCH, 0) {
        Ok(bundled)
    } else {
        Err(Error::InvalidInput)
    }
}
