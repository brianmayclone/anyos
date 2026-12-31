//! What the access list of a key of the machine lets an ordinary user change.
//!
//! Without a list only administrators change these keys. The list of a key, or
//! of the next one above it that has one, can open it to the users of the
//! computer, as setup programs do for a key that their program writes later.
//! Only an administrator sets such a list, see `wxe_key_store`.
use super::{disk::Disk, MAKE, PUT, REMOVE};
use alloc::{string::String, vec};
use libregstore::Found;

const SET_VALUE: u32 = 2;
const CREATE_SUB_KEY: u32 = 4;
const DELETE: u32 = 0x1_0000;
/// Parts of SOFTWARE that no list opens. What is in them decides which
/// programs start for others and for the system, and what everybody may do.
const CLOSED: [&str; 5] = ["Classes", "Clients", "Microsoft", "Policies", "RegisteredApplications"];
/// An ordinary user may write values up to this size, and new entries only
/// into keys with fewer than these. Lists exist for settings, not for storage.
pub(super) const VALUE: usize = 4 + (64 << 10);
pub(super) const ENTRIES: usize = 1024;
/// And only while the file is smaller than 256 MiB. Beyond that the rest
/// belongs to those who manage the computer.
const PAGES: u32 = 1 << 16;
const TOO_MUCH: u32 = 1450; // ERROR_NO_SYSTEM_RESOURCES
/// Longest list, with the word before it. The same as in registry_security.h.
const LIST: usize = 4 + 1024;

/// Whether an entry is for everybody who uses this computer: Everyone,
/// interactive and authenticated users, and the group Users. The same as
/// `key_trustee` in libs/libwxecore/win32/key_security.h.
fn users(sid: &[u8]) -> bool {
    matches!(sid, [1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0]
        | [1, 1, 0, 0, 0, 0, 0, 5, 4 | 11, 0, 0, 0]
        | [1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 33, 2, 0, 0])
}
/// The rights that a list gives to them, on its own key or on those below.
/// Anything that is not plainly a grant, and any damage, gives nothing.
pub(super) fn granted(list: &[u8], below: bool) -> u32 {
    let read = || -> Option<u32> {
        let head = list.get(..8)?;
        let bytes = u16::from_le_bytes([head[2], head[3]]) as usize;
        let mut rest = list.get(8..bytes)?;
        let mut rights = 0;
        for _ in 0..u16::from_le_bytes([head[4], head[5]]) {
            let entry = rest.get(..8)?;
            let size = u16::from_le_bytes([entry[2], entry[3]]) as usize;
            let sid = rest.get(8..size)?;
            let (kind, flags) = (entry[0], entry[1]);
            // Only grants, and none that ends at the next key.
            if kind != 0 || flags & 4 != 0 {
                return None;
            }
            let applies = if below { flags & 2 != 0 } else { flags & 8 == 0 };
            if applies && users(sid) {
                let mask = u32::from_le_bytes([entry[4], entry[5], entry[6], entry[7]]);
                rights |= mask & (SET_VALUE | CREATE_SUB_KEY | DELETE);
                if mask & 0x1000_0000 != 0 { rights |= SET_VALUE | CREATE_SUB_KEY | DELETE; }
                if mask & 0x4000_0000 != 0 { rights |= SET_VALUE | CREATE_SUB_KEY; }
            }
            rest = &rest[size..];
        }
        Some(rights)
    };
    read().unwrap_or(0)
}
/// Whether a list may open this key of the file: it belongs to a program in
/// HKEY_LOCAL_MACHINE\SOFTWARE, in one of both views. All of SYSTEM stays closed.
fn may_open(key: &str) -> bool {
    let mut parts = key.split('\\').map(|part| part.strip_prefix('K'));
    let mut next = || parts.next().flatten();
    let software = next().is_some_and(|root| root.starts_with("80000002"))
        && next().is_some_and(|part| part.eq_ignore_ascii_case("SOFTWARE"));
    let mut name = next();
    if name.is_some_and(|part| part.eq_ignore_ascii_case("Wow6432Node")) {
        name = next();
    }
    software && name.is_some_and(|part| CLOSED.iter().all(|closed| !part.eq_ignore_ascii_case(closed)))
}
/// The rights of a user on this key: its own list decides, or the next above
fn rights(disk: &Disk, key: &str) -> Result<u32, u32> {
    let mut at = key;
    loop {
        let path = alloc::format!("{at}\\S");
        match disk.read(|h| h.find(path.as_bytes())) {
            Ok(Found::Value { bytes }) if (12..=LIST).contains(&bytes) => {
                let mut list = vec![0; bytes];
                let n = disk.read(|h| h.read(path.as_bytes(), 0, &mut list))?;
                return Ok(if n == bytes { granted(&list[4..], at.len() != key.len()) } else { 0 });
            }
            Ok(_) => return Ok(0),
            Err(2 | 3) => {}
            Err(e) => return Err(e),
        }
        match at.rfind('\\') {
            Some(end) if may_open(&at[..end]) => at = &at[..end],
            _ => return Ok(0),
        }
    }
}
/// Whether an ordinary user may make this change in the file of the machine.
/// `path` is the name in the file. The answer to a key that is already there
/// is the same as for an administrator: it exists. `size` is that of a value.
pub(super) fn allow(disk: &Disk, op: u32, path: &str, size: usize) -> Result<(), u32> {
    let there = |key: &str| disk.read(|h| h.find(key.as_bytes()));
    if op == MAKE && matches!(there(path), Ok(Found::Key { .. })) {
        return Err(183);
    }
    let Some((key, last)) = path.rsplit_once('\\') else { return Err(5) };
    if path.split('\\').rev().skip(1).any(|part| !part.starts_with('K')) {
        return Err(5);
    }
    let (key, needed): (String, u32) = match (op, last.as_bytes().first()) {
        (PUT | REMOVE, Some(b'V')) => (key.into(), SET_VALUE),
        (MAKE, Some(b'K')) => (key.into(), CREATE_SUB_KEY),
        (REMOVE, Some(b'K')) => (path.into(), DELETE),
        _ => return Err(5), // also every change of a list
    };
    if !may_open(&key) || rights(disk, &key)? & needed != needed {
        return Err(5);
    }
    if op == REMOVE {
        return Ok(());
    }
    let full = match there(path) {
        Ok(_) => false,
        Err(2) if op == MAKE => disk.read(|h| h.keys(key.as_bytes(), b"", ENTRIES))?.len() >= ENTRIES,
        Err(2) => disk.read(|h| h.values(key.as_bytes()))?.len() >= ENTRIES,
        Err(e) => return Err(e),
    };
    if size > VALUE || full || disk.size() >= PAGES { Err(TOO_MUCH) } else { Ok(()) }
}
