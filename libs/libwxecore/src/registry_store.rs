//! Keys and values of the registry for the parts of WXE that run as programs
//! of anyOS. A path is that of registry.c: the hive, then `K` and the name of
//! each key, at last `V` and the name of a value, with `/` between them.
//!
//! The kernel keeps the registry of the running system, see its module
//! `syscall/windows/hives`. A system that is only being installed on another
//! drive gets folders and files instead. The kernel takes them over when that
//! system opens its registry for the first time.
use crate::rootfs::{ensure_dir, path_exists};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::fs;

fn file(drive: &str, path: &str) -> String { format!("{drive}/Windows/WXERegistry/{path}") }

mod running {
    use super::*;
    use anyos_std::process::{wxe_registry, WxeRegistryCall as Call};

    pub const FIND: u32 = 1;
    pub const PUT: u32 = 3;
    pub const MAKE: u32 = 4;
    pub const REMOVE: u32 = 5;
    const GET: u32 = 2;
    const KEYS: u32 = 7;
    const VALUES: u32 = 8;
    pub const EXISTS: u32 = 183;

    pub fn owns(drive: &str) -> bool { drive == crate::config::DEFAULT_DRIVE_C }

    pub fn call(op: u32, path: &str, data: &[u8], skip: usize, out: &mut [u8]) -> Result<u32, u32> {
        let path = path.replace('/', "\\");
        wxe_registry(&Call::new(op, &path, data, skip, out))
    }
    pub fn read(path: &str) -> Option<Vec<u8>> {
        let mut out = alloc::vec![0; 512];
        loop {
            let size = call(GET, path, &[], 0, &mut out).ok()? as usize;
            let fits = size <= out.len();
            out.resize(size, 0);
            if fits {
                return Some(out);
            }
        }
    }
    /// That of the machine and the own one
    fn hives() -> [String; 2] { [String::from("800000026"), format!("80000001-{:08x}", anyos_std::process::getuid())] }
    /// See `READY` in the kernel
    pub fn ready() -> bool { hives().iter().all(|hive| call(13, hive, &[], 0, &mut []) != Ok(0)) }
    /// Why the registry cannot be used, as an error of Windows. This is asked
    /// before each start, and `anyos_std` has no name for the own keys.
    pub fn trouble() -> Option<u32> {
        hives().iter().find_map(|hive| call(FIND, hive, &[], 0, &mut [0; 16]).err().filter(|e| !matches!(e, 2 | 3)))
    }
    /// See `RENEW` in the kernel
    pub fn renew(own: bool) -> Result<u32, u32> {
        call(12, &hives()[usize::from(own)], &[], 0, &mut [])
    }
    /// See `LATER` in the kernel
    pub fn later() -> u32 { call(11, "", &[], 0, &mut []).unwrap_or(0) }
    /// Names of the keys, or of the values
    pub fn list(path: &str, values: bool) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        let mut out = alloc::vec![0u8; 8192];
        loop {
            let after = names.last().filter(|_| !values).cloned().unwrap_or_default();
            let (op, skip) = if values { (VALUES, names.len()) } else { (KEYS, 0) };
            let Ok(count) = call(op, path, after.as_bytes(), skip, &mut out) else { return names };
            let mut at = 8;
            for _ in 0..count {
                let Some(length) = out.get(at + 16..at + 20) else { return names };
                let length = u32::from_le_bytes([length[0], length[1], length[2], length[3]]) as usize;
                let Some(name) = out.get(at + 20..at + 20 + length) else { return names };
                names.push(String::from_utf8_lossy(name).into_owned());
                at = (at + 20 + length).next_multiple_of(4);
            }
            if count == 0 || out[4] == 0 {
                return names;
            }
        }
    }
}

/// False while the kernel opens the registry, or takes over that of the former
/// version of the system
pub(crate) fn ready() -> bool { running::ready() }

/// What to tell somebody whose registry cannot be used
pub(crate) fn trouble() -> Option<&'static str> {
    Some(match running::trouble()? {
        1015 => "The registry of Windows programs is damaged. WXE has left it as it is. \
                 The command \"wxe repair --registry\" keeps the damaged file and begins an empty registry. \
                 Windows programs then have to be installed again.",
        112 => "The disk is full. Windows programs need room for the registry.",
        _ => "The registry of Windows programs cannot be read.",
    })
}
/// Puts damaged files aside and begins empty ones. Returns whether both the
/// own registry and that of the machine can be used now.
pub(crate) fn renew() -> bool {
    [false, true].iter().all(|own| matches!(running::renew(*own), Ok(_) | Err(running::EXISTS)))
}

/// How many entries an older version of the system changed after the kernel had
/// taken them over
pub(crate) fn changed_by_older_version() -> u32 { running::later() }

pub(crate) fn exists(drive: &str, path: &str) -> bool {
    if running::owns(drive) {
        return running::call(running::FIND, path, &[], 0, &mut [0; 16]).is_ok();
    }
    path_exists(&file(drive, path))
}

/// The type of a value in four bytes, then its data
pub(crate) fn read(drive: &str, path: &str) -> Option<Vec<u8>> {
    if running::owns(drive) {
        return running::read(path);
    }
    fs::read_to_vec(&file(drive, path)).ok()
}

pub(crate) fn write(drive: &str, path: &str, record: &[u8]) -> bool {
    if running::owns(drive) {
        return running::call(running::PUT, path, record, 0, &mut []).is_ok();
    }
    fs::write_bytes(&file(drive, path), record).is_ok()
}

/// Removes a value, or a key without entries.
pub(crate) fn remove(drive: &str, path: &str) -> bool {
    if running::owns(drive) {
        return running::call(running::REMOVE, path, &[], 0, &mut []).is_ok();
    }
    fs::unlink(&file(drive, path)) == 0
}

/// Create a key with everything above it.
pub(crate) fn create(drive: &str, path: &str) -> bool {
    let mut parts = path.match_indices('/').map(|(end, _)| &path[..end]).chain([path]);
    if running::owns(drive) {
        return exists(drive, path)
            || parts.all(|p| matches!(running::call(running::MAKE, p, &[], 0, &mut []), Ok(_) | Err(running::EXISTS)));
    }
    ensure_dir(&format!("{drive}/Windows/WXERegistry")) && parts.all(|p| ensure_dir(&file(drive, p)))
}

fn list(drive: &str, path: &str, values: bool) -> Vec<String> {
    if running::owns(drive) {
        return running::list(path, values);
    }
    let Ok(entries) = fs::read_dir(&file(drive, path)) else { return Vec::new() };
    entries.map(|e| e.name).filter(|n| n.starts_with(if values { 'V' } else { 'K' })).collect()
}
/// Names of the keys in a key, each with its `K`
pub(crate) fn keys(drive: &str, path: &str) -> Vec<String> { list(drive, path, false) }
/// Names of the values of a key, each with its `V`
pub(crate) fn values(drive: &str, path: &str) -> Vec<String> { list(drive, path, true) }
