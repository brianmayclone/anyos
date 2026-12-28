//! What an update is about to do, on the disk, so that the next start can
//! finish it after a power failure. Shared by the updater, the installer and
//! `init`. All names are written as the running system sees them.
use alloc::{format, string::String, vec::Vec};
use anyos_std::fs::{self, File, Write};

/// Also the lock: it exists while an update runs.
const FOLDER: &str = "/System/.sysupdate";
/// One line for each file, written before the first copy is made
const FILES: &str = "/System/.sysupdate/files";
const END: &str = "end";
/// All copies are complete. From here on, the update is finished, not dropped.
const READY: &str = "/System/.sysupdate/ready";
/// A file could not be exchanged, the old ones come back.
const BACK: &str = "/System/.sysupdate/back";
const TRANSFER: &str = "/System/.sysupdate/transfer";
const BOOT: &str = "/boot/";
/// The running system can exchange its kernel, but not its boot loader. Both
/// releases of the loader start both kernels.
const LOADER: &str = "/boot/EFI/";

type Result<T> = core::result::Result<T, &'static str>;
const FAILED: &str = "storage";

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Nothing,
    /// The update had not begun to change the system.
    Dropped,
    /// Files of the system have changed: it must start again.
    Changed,
}

/// Where the volumes of the system are: `("", "/boot")` for the running one.
#[derive(Clone, Copy)]
pub struct Place<'a> {
    pub root: &'a str,
    pub boot: &'a str,
}

impl Place<'_> {
    fn path(&self, name: &str) -> String {
        match name.strip_prefix(BOOT) {
            Some(rest) => format!("{}/{}", self.boot, rest),
            None => format!("{}{}", self.root, name),
        }
    }

    fn name<'p>(&self, path: &'p str) -> (&'static str, &'p str) {
        match path.strip_prefix(self.boot) {
            Some(rest) => ("/boot", rest),
            None => ("", path.strip_prefix(self.root).unwrap_or(path)),
        }
    }
}

/// An error is not the same as a file that does not exist.
fn exists(path: &str) -> Result<bool> {
    let mut stat = [0; 7];
    match fs::lstat_result(path, &mut stat) {
        Ok(0) => Ok(true),
        Err(anyos_std::error::Error::NotFound) => Ok(false),
        _ => Err(FAILED),
    }
}

fn remove(path: &str) -> Result<()> {
    if exists(path)? && fs::unlink(path) != 0 {
        return Err(FAILED);
    }
    Ok(())
}

fn rename(from: &str, to: &str) -> Result<()> {
    if fs::rename(from, to) == 0 { Ok(()) } else { Err(FAILED) }
}

fn write(path: &str, text: &str) -> Result<()> {
    let mut file = File::create(path).map_err(|_| FAILED)?;
    file.write_all(text.as_bytes()).map_err(|_| FAILED)?;
    if !fs::fsync(file.fd() as i32) {
        return Err(FAILED);
    }
    drop(file);
    fs::sync();
    Ok(())
}

/// Target, copy, backup and whether the target existed.
pub type Entry<'a> = (&'a str, &'a str, &'a str, bool);

pub fn begin<'a>(place: Place, files: impl Iterator<Item = Entry<'a>>) -> Result<()> {
    let mut text = String::new();
    for (target, temp, backup, existed) in files {
        for path in [target, temp, backup] {
            let (volume, rest) = place.name(path);
            text.push_str(volume);
            text.push_str(rest);
            text.push('\t');
        }
        text.push_str(if existed { "1\n" } else { "0\n" });
    }
    text.push_str(END);
    write(&place.path(FILES), &text)
}

pub fn ready(place: Place) -> Result<()> {
    write(&place.path(READY), "")
}

pub fn back(place: Place) -> Result<()> {
    write(&place.path(BACK), "")
}

/// Removes the journal and the lock. The list goes first: without it, nothing
/// is exchanged any more.
pub fn finish(place: Place) -> Result<()> {
    fs::sync();
    for name in [FILES, READY, BACK, TRANSFER, FOLDER] {
        remove(&place.path(name))?;
    }
    fs::sync();
    Ok(())
}

pub fn pending(place: Place) -> bool {
    exists(&place.path(FOLDER)) == Ok(true)
}

/// Finishes or drops an update that was interrupted. No other may run. After
/// an error, the journal stays for the next attempt.
pub fn recover(place: Place) -> Result<Outcome> {
    if !exists(&place.path(FOLDER))? {
        return Ok(Outcome::Nothing);
    }
    // Releases up to 0.5.6640 left only the lock and the download.
    let text = if exists(&place.path(FILES))? {
        fs::read_to_string(&place.path(FILES)).map_err(|_| FAILED)?
    } else {
        String::new()
    };
    // Incomplete: not one copy had been made yet.
    let list = text.strip_suffix(END).unwrap_or("");
    let mut files = Vec::new();
    for line in list.lines() {
        if place.root.is_empty() && line.starts_with(LOADER) {
            continue;
        }
        let mut parts = line.split('\t');
        let mut path = || parts.next().map(|name| place.path(name)).ok_or(FAILED);
        let (target, temp, backup) = (path()?, path()?, path()?);
        files.push((target, temp, backup, parts.next() == Some("1"), line.starts_with(BOOT)));
    }
    let back = exists(&place.path(BACK))?;
    let ready = exists(&place.path(READY))?;
    let mut changed = false;
    if back {
        for (target, temp, backup, existed, boot) in files.iter().rev() {
            let (copy, here) = (exists(temp)?, exists(target)?);
            // The boot volume never gives up a working file.
            if exists(backup)? && !(*boot && here) {
                rename(backup, target)?;
                changed = true;
            } else if !existed && !copy && here {
                remove(target)?;
                changed = true;
            }
            remove(temp)?;
        }
    } else if ready {
        for (target, temp, backup, _, boot) in &files {
            let here = exists(target)?;
            if exists(temp)? {
                if *boot && here {
                    remove(backup)?;
                    // Offline, the boot volume exchanges both in one step.
                    if place.root.is_empty() {
                        rename(target, backup)?;
                    }
                }
                rename(temp, target)?;
            } else if !here && exists(backup)? {
                rename(backup, target)?;
            }
            changed = true;
        }
        fs::sync();
        for (_, _, backup, _, _) in files.iter().filter(|file| !file.4) {
            remove(backup)?;
        }
    } else {
        for (_, temp, _, _, _) in &files {
            remove(temp)?;
        }
    }
    finish(place)?;
    Ok(if changed { Outcome::Changed } else { Outcome::Dropped })
}

/// Clears what a release without a journal left behind for one file.
pub fn settle(target: &str, temp: &str, backup: &str, boot: bool) -> Result<()> {
    remove(temp)?;
    if !boot && exists(backup)? {
        // The new file is complete before it gets its name.
        return if exists(target)? { remove(backup) } else { rename(backup, target) };
    }
    Ok(())
}
