//! Puts the shared files of a package below `/Library/Application Support`.
//! The kernel lets an approved installation create the folder of a maker. In it
//! the rights of the folders decide, as everywhere.
use crate::install::{copy, Progress, Result};
use anyos_std::{format, fs, String};
use libdmg::Volume;
use libmxecore::shared::{Shared, FOLDER};

/// What is there already, without following a link.
enum Found {
    Nothing,
    Folder,
    Other,
}

fn look(path: &str) -> Found {
    let mut stat = [0u32; 7];
    match fs::lstat(path, &mut stat) {
        0 if stat[0] == 1 && stat[2] & 1 == 0 => Found::Folder,
        0 => Found::Other,
        _ => Found::Nothing,
    }
}

/// Creates the folder unless it is there. Existing rights stay.
fn folder(path: &str, open: bool) -> Result<()> {
    match look(path) {
        Found::Folder => Ok(()),
        // A link could lead to files of somebody else.
        Found::Other => Err(format!("{} is not a folder", path)),
        Found::Nothing if fs::mkdir(path) == 0 && fs::chmod_unix(path, if open { 0o777 } else { 0o755 }) == 0 => Ok(()),
        Found::Nothing => Err(format!("cannot create {}", path)),
    }
}

fn file(volume: &Volume, item: &Shared, path: &str, buf: &mut [u8], progress: &Progress) -> Result<()> {
    let failed = || format!("cannot write {}", path);
    match look(path) {
        Found::Folder => return Err(failed()),
        Found::Other if fs::unlink(path) != 0 => return Err(failed()),
        _ => {}
    }
    let fd = fs::open(path, fs::O_WRITE | fs::O_CREATE | fs::O_TRUNC);
    if fd == u32::MAX {
        return Err(failed());
    }
    let result = copy(volume, item.node, fd, buf, progress);
    fs::close(fd);
    result.map_err(|e| format!("{}: {}", path, e))?;
    if fs::chmod_unix(path, if item.open { 0o666 } else { 0o644 }) != 0 {
        return Err(failed());
    }
    Ok(())
}

pub fn install(volume: &Volume, list: &[Shared], progress: &Progress) -> Result<()> {
    if list.is_empty() {
        return Ok(());
    }
    let mut parent = String::new();
    for part in FOLDER.split('/') {
        parent = format!("{}/{}", parent, part);
        folder(&parent, false)?;
    }
    let mut buf = anyos_std::vec![0u8; 1 << 20];
    for item in list {
        progress.check()?;
        let path = format!("{}/{}", parent, item.path);
        if item.folder {
            folder(&path, item.open)?;
        } else {
            file(volume, item, &path, &mut buf, progress)?;
        }
    }
    Ok(())
}
