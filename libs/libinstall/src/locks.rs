//! Persistent lock files in the catalog writer's private working directory.
//! Never replace or truncate them while another process may hold the lock.
use crate::repository::{protected, DIRECTORY};
use anyos_std::{error::Error, fs};

pub const STAGING: &str = "/System/var/apkg/staging";
pub const WRITER: &str = "/System/var/apkg/staging/index.lock";
pub const MIRRORS: &str = "/System/var/apkg/staging/mirrors.lock";

pub fn prepare() -> bool {
    if protected(DIRECTORY, true).is_err() || protected(STAGING, true).is_err() {
        return false;
    }
    for path in [WRITER, MIRRORS] {
        let mut info = [0; 7];
        match fs::lstat_result(path, &mut info) {
            Err(Error::NotFound) => {
                if fs::File::open_with(path, fs::O_CREATE | fs::O_WRITE).is_err() {
                    return false;
                }
            }
            Ok(_) if info[0] == 0 && info[2] & 1 == 0 && info[3] == 0 => {}
            _ => return false,
        }
        if fs::chmod(path, 0xf00) != 0 || !private(path) {
            return false;
        }
    }
    true
}

fn private(path: &str) -> bool {
    let mut info = [0; 7];
    fs::lstat(path, &mut info) == 0 && info[2] & 1 == 0 && info[3] == 0 && info[5] & 0xff == 0
}

pub fn acquire(path: &str) -> Result<fs::File, Error> {
    if !matches!(path, WRITER | MIRRORS)
        || protected(DIRECTORY, true).is_err()
        || !private(STAGING)
        || !private(path)
    {
        return Err(Error::PermissionDenied);
    }
    fs::File::open_with(path, fs::O_EXLOCK)
}
