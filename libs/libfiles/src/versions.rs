//! Operations shared by Finder and the versions command. Only delete a
//! selected version. Passing None would remove the entire history.
use alloc::{format, vec::Vec};
use anyos_std::{
    fs::{self, versions as api},
    process, sys, user_dirs,
};

pub use api::Version;
type Result<T> = core::result::Result<T, &'static str>;
const READ: &str = "Could not read the file version.";
const SAVE: &str = "Could not save the copy.";
const PRIVATE: u16 = 0xf00;

fn check_path(path: &str) -> Result<()> {
    if path.is_empty() || path.contains('\0') || path.len() > fs::PATH_MAX {
        return Err("Invalid file or version.");
    }
    Ok(())
}

fn check(path: &str, id: u64) -> Result<()> {
    if id == 0 {
        return Err("Invalid file or version.");
    }
    check_path(path)
}

pub fn list(path: &str) -> Result<Vec<Version>> {
    check_path(path)?;
    api::list(path).map_err(|_| "Could not list file versions.")
}

/// Keep the file alive while reading so the selected version stays pinned.
pub fn open(path: &str, id: u64) -> Result<fs::File> {
    check(path, id)?;
    api::open(path, id).map_err(|_| READ)
}

/// Finder waits for the versions command. Keep the retryable failure
/// distinct from a generic error (1) and invalid arguments (2).
pub const RESTORE_BUSY_EXIT: u32 = 3;
pub const RESTORE_BUSY: &str = "The file is in use. Close it and try restoring again.";

#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    RestoreBusy,
    Other(&'static str),
}

impl From<&'static str> for Failure {
    fn from(message: &'static str) -> Self {
        Self::Other(message)
    }
}

impl Failure {
    pub fn report(self) -> (u32, &'static str) {
        match self {
            Self::RestoreBusy => (RESTORE_BUSY_EXIT, RESTORE_BUSY),
            Self::Other(message) => (1, message),
        }
    }
}

pub fn restore(path: &str, id: u64) -> core::result::Result<(), Failure> {
    check(path, id)?;
    api::restore(path, id).map_err(|error| {
        if error == anyos_std::error::Error::from_errno(16) {
            // EBUSY
            Failure::RestoreBusy
        } else {
            Failure::Other("Could not restore the file version.")
        }
    })
}

pub fn delete(path: &str, id: u64) -> Result<()> {
    check(path, id)?;
    api::delete(path, Some(id)).map_err(|_| "Could not delete the file version.")
}

fn owned_folder(path: &str, owner: u16, private: bool) -> bool {
    let mut stat = [0; 7];
    fs::lstat(path, &mut stat) == 0
        && stat[0] == 1
        && stat[2] & 1 == 0
        && stat[3] == owner as u32
        && (!private || stat[5] as u16 == PRIVATE)
}

/// Only publish a complete file, under a name which is still free. Native
/// rename_new checks both paths without following links on one exFAT volume.
pub fn save(path: &str, id: u64, destination: &str) -> Result<()> {
    check(destination, id)?;
    let size = list(path)?.iter().find(|v| v.id == id).ok_or(READ)?.size;
    let home = user_dirs::home().ok_or(SAVE)?;
    let uid = process::getuid();
    let mut salt = [0; 16];
    if !owned_folder("/Users", 0, false)
        || !owned_folder(&home, uid, false)
        || !sys::random_strong(&mut salt)
    {
        return Err(SAVE);
    }
    let dir = format!("{home}/.version-{:032x}", u128::from_le_bytes(salt));
    let part = format!("{dir}/copy");
    if part.len() > fs::PATH_MAX || fs::mkdir(&dir) != 0 {
        return Err(SAVE);
    }
    let result = (|| {
        if fs::chmod(&dir, PRIVATE) != 0
            || !owned_folder(&dir, uid, true)
            || fs::read_dir(&dir)
                .map_err(|_| SAVE)?
                .any(|e| !matches!(e.name.as_str(), "." | ".."))
        {
            return Err(SAVE);
        }
        // copy_to creates or truncates its target. Give it only a fresh
        // private name, never the path chosen by the user.
        let result = api::copy_to(path, id, &part)
            .map_err(|_| SAVE)
            .and_then(|_| {
                let mut stat = [0; 7];
                if fs::lstat(&part, &mut stat) != 0
                    || stat[0] != 0
                    || stat[2] & 1 != 0
                    || stat[3] != uid as u32
                    || fs::full_size(&part, stat[1]) != size
                {
                    return Err(SAVE);
                }
                fs::rename_new(&part, destination).map_err(|code| match code {
                    17 => "A file with this name already exists.",
                    18 => "Choose a location on your home volume.",
                    _ => SAVE,
                })
            });
        if result.is_err() {
            fs::unlink(&part);
        }
        result
    })();
    fs::unlink(&dir);
    result
}
