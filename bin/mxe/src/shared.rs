//! Puts the shared files of a package below `/Library/Application Support`.
//! The kernel lets an approved installation create the folder of a maker. In it
//! the rights of the folders decide, as everywhere.
use crate::install::{copy, Progress, Result};
use anyos_std::{format, fs, posix, process, String, Vec};
use libdmg::Volume;
use libmxecore::shared::{Shared, FOLDER};

/// Every user may add something, as the package wants, but not replace or delete
/// what belongs to others.
const OPEN_FOLDER: u16 = 0o1777;

/// What is there already, without following a link.
enum Found {
    Nothing,
    Folder { owner: u32, mode: u32 },
    Other,
}

fn look(path: &str) -> Found {
    let mut stat = [0u32; 7];
    match fs::lstat(path, &mut stat) {
        0 if stat[0] == 1 && stat[2] & 1 == 0 => Found::Folder { owner: stat[3], mode: stat[5] },
        0 => Found::Other,
        _ => Found::Nothing,
    }
}

/// Creates the folder unless it is there. `trusted` are the accounts whose
/// folders may be used: in an open folder anybody could have prepared one.
fn folder(path: &str, open: bool, trusted: &[u32]) -> Result<()> {
    match look(path) {
        Found::Folder { owner, .. } if !trusted.is_empty() && !trusted.contains(&owner) => {
            Err(format!("{} belongs to another account", path))
        }
        // Earlier versions let everybody delete the files of others there.
        Found::Folder { mode, .. } if open && mode as u16 == posix::encode(0o777, true) => {
            fs::chmod_unix(path, OPEN_FOLDER);
            Ok(())
        }
        // Other rights stay.
        Found::Folder { .. } => Ok(()),
        // A link could lead to files of somebody else.
        Found::Other => Err(format!("{} is not a folder", path)),
        Found::Nothing => {
            let made = fs::mkdir(path) == 0 && fs::chmod_unix(path, if open { OPEN_FOLDER } else { 0o755 }) == 0;
            // It was open to all until its rights were set.
            if made && fs::read_dir(path).is_ok_and(|mut items| items.all(|i| matches!(i.name.as_str(), "." | ".."))) {
                Ok(())
            } else {
                Err(format!("cannot create {}", path))
            }
        }
    }
}

fn file(volume: &Volume, item: &Shared, path: &str, buf: &mut [u8], progress: &Progress) -> Result<()> {
    let failed = || format!("cannot write {}", path);
    match look(path) {
        Found::Folder { .. } => return Err(failed()),
        Found::Other if fs::unlink(path) != 0 => return Err(failed()),
        _ => {}
    }
    let fd = fs::open(path, fs::O_WRITE | fs::O_CREATE | fs::O_TRUNC);
    if fd == u32::MAX {
        return Err(failed());
    }
    // Before anything is in it. Until then every account could write to it.
    let closed = fs::chmod_unix(path, if item.open && !item.program { 0o666 } else { 0o644 }) == 0;
    let result = if closed { copy(volume, item.node, fd, buf, progress) } else { Err(String::from("cannot set its rights")) };
    fs::close(fd);
    result.map_err(|e| format!("{}: {}", path, e))
}

pub fn install(volume: &Volume, list: &[Shared], progress: &Progress) -> Result<()> {
    if list.is_empty() {
        return Ok(());
    }
    let mut parent = String::new();
    for part in FOLDER.split('/') {
        parent = format!("{}/{}", parent, part);
        folder(&parent, false, &[])?;
    }
    // Only an approved installation can create the folder of a maker, so its owner is trusted.
    let mut trusted = Vec::new();
    let mut buf = anyos_std::vec![0u8; 1 << 20];
    for item in list {
        progress.check()?;
        let path = format!("{}/{}", parent, item.path);
        if !item.path.contains('/') {
            folder(&path, item.open, &[])?;
            trusted = Vec::from([0, process::getuid() as u32]);
            if let Found::Folder { owner, .. } = look(&path) {
                trusted.push(owner);
            }
        } else if item.folder {
            folder(&path, item.open, &trusted)?;
        } else {
            file(volume, item, &path, &mut buf, progress)?;
        }
    }
    Ok(())
}
