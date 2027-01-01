//! Keep drafts inaccessible until the entire document is durable.
use alloc::string::String;
use anyos_std::{
    error::Error,
    fs::{self, Write},
    sys::uptime_ms,
};
use libinstall::repository::{protected, DIRECTORY, INDEX, TIMEOUT_MS};

const STAGING: &str = "/System/var/apkg/staging";
const DRAFT: &str = "/System/var/apkg/staging/index.new";
const MIRRORS: &str = "/System/etc/apkg/mirrors.conf";
const DEFAULT: &str = "https://anyos-pkg.web.app";

fn directory(path: &str, mode: u16) -> bool {
    let mut info = [0; 7];
    if fs::lstat_result(path, &mut info) == Err(Error::NotFound) {
        if fs::mkdir(path) != 0 {
            return false;
        }
    }
    fs::lstat(path, &mut info) == 0
        && info[0] == 1
        && info[2] & 1 == 0
        && info[3] == 0
        && fs::chmod(path, mode) == 0
        && protected(path, true).is_ok()
}

pub fn prepare() -> bool {
    let mut info = [0; 7];
    let mirror_ok = match fs::lstat_result(MIRRORS, &mut info) {
        Err(Error::NotFound) => true,
        Ok(_) if info[0] == 0 && info[2] & 1 == 0 && info[3] == 0 => {
            info[5] & 0xee == 0 || fs::chmod(MIRRORS, 0xf11) == 0
        }
        _ => false,
    };
    mirror_ok && directory(DIRECTORY, 0xf11) && directory(STAGING, 0xf00)
}

pub fn source() -> Option<String> {
    match protected(MIRRORS, false) {
        Err(Error::NotFound) => Some(DEFAULT.into()),
        Ok(n) if n <= 64 * 1024 => {
            let config = fs::read_to_string(MIRRORS).ok()?;
            Some(
                config
                    .lines()
                    .map(str::trim)
                    .find(|s| crate::fetch::valid_base(s))
                    .unwrap_or(DEFAULT)
                    .into(),
            )
        }
        _ => None,
    }
}

pub fn publish(bytes: &[u8], start: u32) -> Option<()> {
    // Remove an abandoned draft without opening it or following links.
    let mut info = [0; 7];
    match fs::lstat_result(DRAFT, &mut info) {
        Err(Error::NotFound) => {}
        Ok(_) if fs::unlink(DRAFT) == 0 => {}
        _ => return None,
    }
    let mut file = fs::File::create(DRAFT).ok()?;
    file.write_all(bytes).ok()?;
    if fs::chmod(DRAFT, 0xf11) != 0 || !fs::fsync(file.fd() as i32) {
        return None;
    }
    drop(file);
    if protected(DRAFT, false).ok()? as usize != bytes.len()
        || fs::read_to_vec(DRAFT).ok()? != bytes
        || uptime_ms().wrapping_sub(start) >= TIMEOUT_MS
    {
        return None;
    }
    (fs::rename(DRAFT, INDEX) == 0).then_some(())
}
