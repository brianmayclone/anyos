//! Installers kept on this computer. Reading the list of releases is in libprep.
use crate::net::{self, Error, Result, Stop};
use libprep::release::{checksum, latest, sort, RELEASES};
pub use libprep::release::{newer, newest, parse, Release};
use std::{fs, path::{Path, PathBuf}};

/// Ask GitHub. Without a network the last answer serves; the second value
/// tells whether the list is current.
pub fn list(cache: &Path) -> Result<(Vec<Release>, bool)> {
    let file = cache.join("releases.json");
    match net::text(RELEASES, None, &Stop::default()) {
        Ok(text) if !parse(&text).is_empty() => {
            let _ = fs::create_dir_all(cache).and_then(|_| fs::write(&file, &text));
            Ok((parse(&text), true))
        }
        other => {
            let mut old = parse(&fs::read_to_string(file).unwrap_or_default());
            if let Ok(new) = latest(&Stop::default()) {
                if !old.iter().any(|r| r.tag == new.tag) {
                    old.push(new);
                    sort(&mut old);
                }
                return Ok((old, true));
            }
            if old.is_empty() { Err(other.err().unwrap_or(Error::Network("empty".into()))) } else { Ok((old, false)) }
        }
    }
}

/// Release with its files on this computer
pub trait Kept {
    fn path(&self, cache: &Path) -> PathBuf;
    fn kept(&self, cache: &Path) -> bool;
    /// Bytes of an unfinished download
    fn begun(&self, cache: &Path) -> u64;
    fn forget(&self, cache: &Path);
    /// The published checksum. A kept one serves without a network.
    fn sum(&self, cache: &Path, stop: &Stop) -> Result<[u8; 32]>;
    /// Load the installer unless it is there, and check it in any case.
    /// `progress` gets the part that is loaded and the part that is checked.
    fn get(&self, cache: &Path, stop: &Stop, progress: &mut dyn FnMut(f32, f32)) -> Result<PathBuf>;
}
impl Kept for Release {
    fn path(&self, cache: &Path) -> PathBuf {
        cache.join("iso").join(format!("{}.iso", self.tag))
    }
    fn kept(&self, cache: &Path) -> bool {
        self.path(cache).is_file()
    }
    fn begun(&self, cache: &Path) -> u64 {
        fs::metadata(self.path(cache).with_extension("part")).map_or(0, |m| m.len().min(self.bytes))
    }
    fn forget(&self, cache: &Path) {
        for end in ["iso", "part", "sha256"] {
            let _ = fs::remove_file(cache.join("iso").join(format!("{}.{end}", self.tag)));
        }
    }
    fn sum(&self, cache: &Path, stop: &Stop) -> Result<[u8; 32]> {
        let file = cache.join("iso").join(format!("{}.sha256", self.tag));
        let text = match net::text(&self.sums, None, stop) {
            Ok(text) => {
                fs::write(&file, &text).map_err(Error::Disk)?;
                text
            }
            Err(e) => fs::read_to_string(&file).map_err(|_| e)?,
        };
        checksum(&text).ok_or(Error::Damaged)
    }
    fn get(&self, cache: &Path, stop: &Stop, progress: &mut dyn FnMut(f32, f32)) -> Result<PathBuf> {
        fs::create_dir_all(cache.join("iso")).map_err(Error::Disk)?;
        let sum = self.sum(cache, stop)?;
        let whole = self.path(cache);
        let part = whole.with_extension("part");
        for again in [false, true] {
            if !whole.is_file() {
                net::file(&self.image, &part, self.bytes, stop, &mut |n, all| progress(n as f32 / all as f32, 0.0))?;
            }
            let there = if whole.is_file() { &whole } else { &part };
            if net::digest(there, stop, &mut |n, all| progress(1.0, n as f32 / all as f32))? == sum {
                if there == &part {
                    fs::rename(&part, &whole).map_err(Error::Disk)?;
                }
                return Ok(whole);
            }
            // Once more from the start
            let _ = fs::remove_file(there);
            if again {
                break;
            }
        }
        Err(Error::Damaged)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// With a network: `cargo test -- --ignored`
    #[test]
    #[ignore]
    fn finds_the_newest_without_the_interface() {
        let r = latest(&Stop::default()).unwrap();
        println!("{r:?}");
        assert!(r.tag.starts_with('v') && r.bytes > 100 << 20);
        let cache = std::env::temp_dir().join(format!("anyos-prep-{}", std::process::id()));
        fs::create_dir_all(cache.join("iso")).unwrap();
        r.sum(&cache, &Stop::default()).unwrap();
        fs::remove_dir_all(cache).unwrap();
    }
}
