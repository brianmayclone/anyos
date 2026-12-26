//! The list of Debian packages in the cache. It is only used as Debian signed
//! it, and only from memory: the file could change after the check.
use crate::{
    apt_release::{matches, Release},
    config::LxeConfig,
    index::PackageLookup,
    package::{download_url, read_file, report_progress, InstallProgress},
    rootfs::{ensure_own_dir, write_bytes_atomic},
};
use alloc::{format, string::String, vec::Vec};
use anyos_std::{fs, println};

const MAX_RELEASE: usize = 4 << 20;
const MAX_INDEX: usize = 512 << 20;

/// The list in the cache, without the network and without writing.
pub(crate) fn load(config: &LxeConfig) -> Option<Vec<u8>> {
    let release = Release::open(&read_file(&config.release_file(), MAX_RELEASE)?, &config.apt_dist)?;
    let (digest, size) = release.file(&config.package_index_name())?;
    let index = read_file(&config.package_index_txt(), size)?;
    matches(&index, digest).then_some(index)
}

pub(crate) fn load_or_fetch(config: &LxeConfig, progress: &mut InstallProgress) -> Option<Vec<u8>> {
    progress.phase("apt index", "checking cache");
    let index = load(config);
    progress.cached_index = index.is_some();
    index.or_else(|| fetch(config, progress))
}

/// A failed attempt leaves the list of an offline installation alone.
pub(crate) fn fetch(config: &LxeConfig, progress: &mut InstallProgress) -> Option<Vec<u8>> {
    if !libzip_client::init() {
        progress.finish();
        println!("lxe apt: libzip unavailable");
        return None;
    }
    ensure_own_dir(config, &config.cache);
    for attempt in 1..=config.download_attempts {
        progress.phase("apt index download", &format!("attempt {attempt}/{}", config.download_attempts));
        progress.finish();
        match attempt_fetch(config, progress) {
            Ok(index) => {
                println!("lxe apt: package index ready ({} bytes)", index.len());
                return Some(index);
            }
            Err(_) if progress.space_error.is_some() => return None,
            Err(error) => println!("lxe apt: {error}"),
        }
    }
    None
}

fn attempt_fetch(config: &LxeConfig, progress: &mut InstallProgress) -> Result<Vec<u8>, &'static str> {
    let signed = download(config, &config.release_url(), MAX_RELEASE, progress).ok_or("cannot download the signed package list, is there an internet connection?")?;
    let release = Release::open(&signed, &config.apt_dist).ok_or("the release file has no valid signature of Debian")?;
    let name = config.package_index_name();
    let packed_name = format!("{name}.gz");
    let missing = "the release file does not name the package index";
    let (digest, size) = release.file(&name).filter(|f| f.1 <= MAX_INDEX).ok_or(missing)?;
    let (packed_digest, packed_size) = release.file(&packed_name).ok_or(missing)?;
    // Under this name the server also keeps the list of a moment ago.
    let url = if release.by_hash() {
        let folder = name.rsplit_once('/').map_or("", |p| p.0);
        config.release_path(&format!("{folder}/by-hash/SHA256/{packed_digest}"))
    } else {
        config.release_path(&packed_name)
    };
    let packed = download(config, &url, packed_size, progress).ok_or("cannot download the package index")?;
    if !matches(&packed, packed_digest) {
        return Err("the package index is not the one Debian signed");
    }
    progress.phase("apt index decompress", &format!("{} bytes gzip", packed.len()));
    let index = libzip_client::gunzip(&packed).ok_or("cannot decompress the package index")?;
    drop(packed);
    if index.len() != size || !matches(&index, digest) {
        return Err("the package index is not the one Debian signed");
    }
    let lookup = PackageLookup::new(&config.apt_arch, &index);
    if let Some(name) = config.index_required_packages.iter().find(|name| lookup.find(name).is_none()) {
        println!("lxe apt: package index missing '{name}'");
        return Err("the package index is not complete");
    }
    drop(lookup);
    report_progress("resolve", 0, 0);
    for (path, data) in [(config.package_index_txt(), &index), (config.release_file(), &signed)] {
        if !write_bytes_atomic(&path, data) {
            progress.write_blocked(&path, data.len());
            return Err("cannot store the package index");
        }
    }
    // Earlier versions kept the compressed list as well.
    let _ = fs::unlink(&format!("{}.gz", config.package_index_txt()));
    Ok(index)
}

fn download(config: &LxeConfig, url: &str, limit: usize, progress: &mut InstallProgress) -> Option<Vec<u8>> {
    let path: String = format!("{}/.apt-index", config.cache);
    let data = download_url(config, url, &path, progress).then(|| read_file(&path, limit)).flatten();
    let _ = fs::unlink(&path);
    data
}
