//! Package manager configuration: paths, mirror list management.

use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::{fs, fs::Write};
use libinstall::mirrors;

/// Base directory for apkg state and configuration.
pub const APKG_DIR: &str = "/System/etc/apkg";
/// Installed package database.
pub const INSTALLED_PATH: &str = "/System/etc/apkg/installed.json";
/// Download cache directory.
pub const CACHE_DIR: &str = "/System/etc/apkg/cache";
/// Backup directory for system packages.
pub const BACKUP_DIR: &str = "/System/etc/apkg/backup";

/// Ensure all apkg directories exist.
pub fn ensure_dirs() {
    fs::mkdir(APKG_DIR);
    fs::mkdir(CACHE_DIR);
    fs::mkdir(BACKUP_DIR);
}

pub fn read_mirrors() -> Vec<String> {
    mirrors::sources().unwrap_or_else(|_| {
        anyos_std::println!("apkg: cannot read package mirrors");
        anyos_std::process::exit(1)
    })
}

/// Only publish a complete file. Keep the existing comments and line order.
pub fn change_mirror(url: &str, add: bool) -> Result<bool, &'static str> {
    if anyos_std::process::getuid() != 0 {
        return Err("only an administrator can edit package mirrors");
    }
    const TMP: &str = "/System/etc/apkg/mirrors.new";
    let _lock = libinstall::locks::acquire(libinstall::locks::MIRRORS)
        .map_err(|_| "cannot lock package mirror settings")?;
    let old = mirrors::configuration().map_err(|_| "cannot read package mirrors")?;
    let Some(content) = mirrors::edit(&old, url, add)? else {
        return Ok(false);
    };
    let failed = "cannot save package mirrors";
    match fs::lstat_result(TMP, &mut [0; 7]) {
        Err(anyos_std::error::Error::NotFound) => {}
        Ok(_) if fs::unlink(TMP) == 0 => {}
        _ => return Err(failed),
    }
    let mut file = fs::File::create(TMP).map_err(|_| failed)?;
    file.write_all(content.as_bytes()).map_err(|_| failed)?;
    if fs::chmod(TMP, 0xf11) != 0 || !fs::fsync(file.fd() as i32) {
        return Err(failed);
    }
    drop(file);
    if fs::rename(TMP, mirrors::PATH) != 0 {
        return Err(failed);
    }
    Ok(true)
}

/// Build the full URL for a package file on a given mirror.
/// `mirror_url` = base URL, `arch` = "x86_64" or "aarch64",
/// `filename` = package archive filename.
pub fn package_url(mirror_url: &str, arch: &str, filename: &str) -> String {
    let base = mirror_url.trim_end_matches('/');
    alloc::format!("{}/packages/{}/{}", base, arch, filename)
}

/// Get the current architecture string.
pub fn arch() -> &'static str {
    #[cfg(target_arch = "x86_64")]
    {
        "x86_64"
    }
    #[cfg(target_arch = "aarch64")]
    {
        "aarch64"
    }
}
