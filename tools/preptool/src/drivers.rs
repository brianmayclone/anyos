//! Driver packages kept from earlier runs. Search and checks are in libprep.
use crate::net;
use libprep::{
    chips::Chip,
    drivers::{fetch, pick, Package},
};
use std::{
    collections::BTreeMap,
    fs, io,
    path::Path,
    time::{Duration, SystemTime},
};

/// Days before the catalog is asked again
const FRESH: u64 = 14;
const NOTE: &str = "package.json";

/// A package kept from an earlier run. The signature is checked again.
fn kept(folder: &Path, chip: &Chip) -> Option<(Package, bool)> {
    let note = folder.join(NOTE);
    let age = SystemTime::now().duration_since(fs::metadata(&note).ok()?.modified().ok()?);
    let mut files = BTreeMap::new();
    for e in fs::read_dir(folder).ok()?.flatten() {
        let name = e.file_name().into_string().ok()?;
        if name != NOTE {
            files.insert(name, fs::read(e.path()).ok()?);
        }
    }
    let whole = !fs::read_to_string(&note).ok()?.contains("\"whole\":false");
    let fresh = whole && age.is_ok_and(|a| a < Duration::from_secs(FRESH * 86_400));
    Some((pick(&files, chip)?, fresh))
}
pub fn is_kept(cache: &Path, chip: &Chip) -> bool {
    cache.join(chip.key).join(NOTE).is_file()
}
fn keep(folder: &Path, package: &Package, whole: bool) -> io::Result<()> {
    let new = folder.with_extension("new");
    let _ = fs::remove_dir_all(&new);
    fs::create_dir_all(&new)?;
    for (name, data) in &package.files {
        fs::write(new.join(name), data)?;
    }
    let note = serde_json::json!({ "version": package.version, "date": package.date, "boards": package.boards, "whole": whole });
    fs::write(new.join(NOTE), note.to_string())?;
    let _ = fs::remove_dir_all(folder);
    fs::rename(new, folder)
}

/// The package for a chip, from the cache or from Microsoft
pub fn get(cache: &Path, chip: &Chip, stop: &net::Stop, progress: &mut dyn FnMut(u64, u64)) -> net::Result<Option<Package>> {
    let folder = cache.join(chip.key);
    let old = kept(&folder, chip);
    if let Some((package, true)) = old {
        return Ok(Some(package));
    }
    match (fetch(stop, chip, progress), old) {
        (Err(net::Error::Stopped), _) => Err(net::Error::Stopped),
        // Without a network the older package still serves.
        (Err(_) | Ok((None, _)), Some((package, _))) => Ok(Some(package)),
        (Ok((Some(package), whole)), _) => {
            keep(&folder, &package, whole).map_err(net::Error::Disk)?;
            Ok(Some(package))
        }
        (other, None) => other.map(|(package, _)| package),
    }
}
