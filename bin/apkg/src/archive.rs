//! Fetches a package of the index and puts its files into the system.

use crate::index::PackageInfo;
use crate::{config, download};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::{crypto, fs};

/// Returns the installed files. After an error the system is as before.
pub fn install(pkg: &PackageInfo, mirrors: &[String]) -> Result<Vec<String>, String> {
    if pkg.md5.is_empty() {
        return Err(String::from("the index has no checksum for it"));
    }
    let archive = format!("{}/{}", config::CACHE_DIR, pkg.filename);
    if fs::stat(&archive, &mut [0; 7]) != 0 {
        let load = |mirror: &String| download::download_verbose(&config::package_url(mirror, config::arch(), &pkg.filename), &archive);
        if !mirrors.iter().any(load) {
            return Err(String::from("the download failed"));
        }
    }
    let data = fs::read_to_vec(&archive).map_err(|_| String::from("the download cannot be read"))?;
    if crypto::md5_hex(&data)[..] != *pkg.md5.as_bytes() {
        fs::unlink(&archive);
        return Err(String::from("the checksum differs"));
    }
    drop(data);
    libinstall::install_package_archive(&archive, "/").map(|done| done.files)
}
