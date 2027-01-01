//! The registry of Windows programs on the disk: one file for the machine and
//! one for each user. `libregstore` describes the file, `disk` holds one with
//! the pages in use, `writer` opens the files and writes changes.
//!
//! Only the kernel gets to the files (`hidden`). Programs name a key or value
//! by the path that libwxecore builds, and each call checks who asks.
mod disk;
mod frames;
mod grants;
mod import;
mod merge;
#[cfg(feature = "kunit")]
pub(crate) mod test;
mod writer;

use crate::fs::permissions::{check_permission, PERM_MODIFY, PERM_READ};
use crate::fs::vfs::tmpfs::encode_mode;
use crate::syscall::handlers::helpers::{copy_to_user_bytes, copy_user_bytes};
use crate::task::{scheduler, users::windows_setup};
use alloc::{string::String, vec::Vec};
use libregstore::{Entry, Found, PART};
pub(crate) use writer::{renew, settle, still, thread, Still};

pub(super) const SERVICE: u32 = 0x0336;
const FIND: u32 = 1;
const GET: u32 = 2;
const PUT: u32 = 3;
const MAKE: u32 = 4;
const REMOVE: u32 = 5;
const MOVE: u32 = 6;
const KEYS: u32 = 7;
const VALUES: u32 = 8;
const FLUSH: u32 = 9;
/// Whether there is a volatile key of this name
const VOLATILE: u32 = 10;
/// After an update: how many keys and values an older version of the system
/// changed after they were taken over. Only for those who manage the machine.
const LATER: u32 = 11;
/// Puts a damaged file aside and begins an empty one. Only on request of
/// somebody who may change its keys: nothing of that happens by itself.
const RENEW: u32 = 12;
/// 1 if the file is open, 0 if it is being opened. After an update that can
/// take a minute, because the keys of the former version are taken over.
const READY: u32 = 13;
/// Flag of `PUT`: only if there is none
const FRESH: u32 = 1;

const PATH: usize = 4096;
const VALUE: usize = (1 << 20) + 4;
/// Entries listed at once
const LIST: usize = 256;
const LIST_BYTES: usize = 1 << 16;

/// Whose keys a file has
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Owner {
    Machine,
    User(u16),
}
impl Owner {
    /// By the first part of a path: the number of the predefined key, then
    /// either the user or the view of 32-bit and 64-bit programs
    fn of(hive: &str) -> Option<Self> {
        if let Some(uid) = hive.strip_prefix("80000001-") {
            return u16::from_str_radix(uid, 16).ok().filter(|_| uid.len() == 8).map(Self::User);
        }
        let known = hive.starts_with("8000000") && matches!(hive.len(), 8 | 9) && hive.bytes().all(|b| b.is_ascii_hexdigit());
        known.then_some(Self::Machine)
    }
    /// Root and approved installations change the machine and may see every
    /// user. The others have their own keys and read those of the machine.
    /// Limits of a sandbox count as they do for files.
    fn permits(self, writes: bool) -> bool {
        let (uid, gid) = (scheduler::current_thread_uid(), scheduler::current_thread_gid());
        let manages = windows_setup::manages();
        let (owner, group) = match self {
            Self::Machine if writes && !manages => return false,
            // Every user may read these. The driver in a worker of the graphics service looks
            // up its settings for each device, also after the worker has given up its rights.
            Self::Machine if !writes && crate::drivers::gpu::service::worker().is_some() => return true,
            Self::Machine if windows_setup::available() => (windows_setup::UID, windows_setup::GID),
            Self::Machine => (0, 0),
            Self::User(user) if user == uid => (uid, gid),
            Self::User(_) => return manages,
        };
        manages || check_permission(owner, group, encode_mode(0o755, false), if writes { PERM_MODIFY } else { PERM_READ })
    }
    /// Whether the access lists of this file count for the caller: a user of
    /// this computer without the limits of a sandbox
    fn listed(self) -> bool {
        let (uid, _, limits) = scheduler::current_thread_credentials();
        self.lists_serve(uid, !limits.is_none()) && self.permits(false)
    }
    fn lists_serve(self, uid: u16, sandboxed: bool) -> bool {
        self == Self::Machine && uid >= 1000 && !sandboxed
    }
}

/// Programs find nothing at this folder and in it, whoever asks.
pub(crate) fn hidden(path: &str) -> bool {
    let mut parts = path.split('/').filter(|part| !part.is_empty());
    let mut folder = writer::FOLDER.split('/').skip(1);
    folder.all(|name| parts.next().is_some_and(|part| part.eq_ignore_ascii_case(name)))
        && !writer::may_enter(scheduler::current_tid())
}
/// The same for a path on this volume, however somebody got there
pub(crate) fn hidden_on(fs: &crate::fs::exfat::ExFatFs, path: &str) -> bool {
    hidden(path) && crate::fs::vfs::system_volume(fs)
}
/// None of the folders around it gets another name, or goes.
pub(crate) fn fixed(path: &str) -> bool {
    let path = path.trim_end_matches('/');
    let around = writer::FOLDER.get(..path.len()).is_some_and(|p| p.eq_ignore_ascii_case(path))
        && writer::FOLDER[path.len()..].bytes().next().is_none_or(|b| b == b'/');
    around && !path.is_empty() && !writer::is_writer(scheduler::current_tid())
}

/// What a program passes, the same for all kinds of programs
struct Call {
    op: u32,
    flags: u32,
    path: String,
    /// Two pieces that are stored behind each other
    data: [(u64, usize); 2],
    skip: usize,
    out: u64,
    room: usize,
}
const CALL: usize = 64;
impl Call {
    fn read(at: u64) -> Option<Self> {
        let b = copy_user_bytes(at, CALL, CALL)?;
        let u32_at = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        let u64_at = |i: usize| u64::from(u32_at(i)) | u64::from(u32_at(i + 4)) << 32;
        let length = u32_at(8) as usize;
        let path = if length == 0 { Vec::new() } else { copy_user_bytes(u64_at(16), length, PATH)? };
        Some(Self {
            op: u32_at(0),
            flags: u32_at(4),
            path: String::from_utf8(path).ok().filter(|p| p.is_ascii())?,
            skip: u32_at(12) as usize,
            data: [(u64_at(24), u32_at(56) as usize), (u64_at(32), u32_at(60) as usize)],
            out: u64_at(40),
            room: u32_at(48) as usize,
        })
    }
    fn bytes(&self, i: usize, most: usize) -> Result<Vec<u8>, u32> {
        match self.data[i] {
            (_, 0) => Ok(Vec::new()),
            (_, n) if n > most => Err(87),
            (at, n) => copy_user_bytes(at, n, most).ok_or(998),
        }
    }
    fn answer(&self, bytes: &[u8]) -> Result<(), u32> {
        if bytes.is_empty() || copy_to_user_bytes(self.out, bytes, bytes.len()) { Ok(()) } else { Err(998) }
    }
}
/// Whose key a path names, and its name in that file
fn place(path: &str) -> Result<(Owner, String), u32> {
    let owner = Owner::of(path.split('\\').next().unwrap_or("")).ok_or(123u32)?;
    Ok((owner, alloc::format!("K{path}")))
}
fn put_entry(out: &mut Vec<u8>, name: &[u8], found: Found) {
    let (kind, size, time) = match found {
        Found::Key { time, .. } => (0x10u32, 0, time),
        Found::Value { bytes } => (0x80, bytes as u32, 0),
    };
    out.extend_from_slice(&kind.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&time.to_le_bytes());
    out.extend_from_slice(&(name.len() as u32).to_le_bytes());
    out.extend_from_slice(name);
    out.resize(out.len().next_multiple_of(4), 0);
}
/// Number of entries, whether more follow, and the entries
fn entries(call: &Call, all: &[Entry], full: bool) -> Result<u64, u32> {
    let room = call.room.min(LIST_BYTES);
    let mut out = alloc::vec![0u8; 8];
    let mut count = 0u32;
    for entry in all {
        let before = out.len();
        put_entry(&mut out, &entry.name, entry.found);
        if out.len() > room {
            out.truncate(before);
            break;
        }
        count += 1;
    }
    if count == 0 && !all.is_empty() {
        return Err(234);
    }
    out[..4].copy_from_slice(&count.to_le_bytes());
    out[4] = u8::from(full || (count as usize) < all.len());
    call.answer(&out)?;
    Ok(u64::from(count))
}

fn later() -> Result<u64, u32> {
    let mut count = 0;
    for hive in crate::fs::vfs::read_dir(writer::FORMER).unwrap_or_default() {
        let Some(owner) = Owner::of(&hive.name) else { continue };
        let disk = writer::disk(owner)?;
        let n = import::later(alloc::format!("{}/{}", writer::FORMER, hive.name), disk.completed());
        if n > 0 {
            count += u64::from(n);
            disk.reported();
        }
    }
    Ok(count)
}

/// Returns what the call tells, or an error of Windows.
fn serve(at: u64) -> Result<u64, u32> {
    let call = Call::read(at).ok_or(87u32)?;
    if call.op == LATER {
        return if windows_setup::manages() { later() } else { Err(5) };
    }
    // The folder of all hives is always there.
    if call.path.is_empty() {
        return match call.op {
            FIND => {
                let mut out = Vec::new();
                put_entry(&mut out, b"", Found::Key { number: 0, time: 0 });
                call.answer(&out[..16]).map(|_| 0)
            }
            MAKE => Err(183),
            VOLATILE => Err(2),
            _ => Err(5),
        };
    }
    let (owner, name) = place(&call.path)?;
    let path = name.as_bytes();
    let writes = matches!(call.op, PUT | MAKE | REMOVE | MOVE | RENEW);
    if !owner.permits(writes) {
        // An access list can open a key of the machine to its users.
        if !matches!(call.op, PUT | MAKE | REMOVE) || !owner.listed() {
            return Err(5);
        }
        grants::allow(&*writer::disk(owner)?, call.op, &name, call.data[0].1.saturating_add(call.data[1].1))?;
    }
    if call.op == VOLATILE {
        return if super::registry::present(&call.path) { Ok(0) } else { Err(2) };
    }
    if call.op == READY {
        return Ok(u64::from(writer::ready(owner)));
    }
    if call.op == RENEW {
        let damaged = match writer::disk(owner) {
            Ok(disk) => disk.damaged(),
            Err(e) => e == disk::DAMAGED,
        };
        return if !damaged { Err(183) } else if writer::renew_owner(owner) { Ok(0) } else { Err(1016) };
    }
    let disk = match writer::disk(owner) {
        // There is no room for the first file of this user. Nothing is in it.
        Err(112) if !writes && writer::nothing_yet(owner) => return Err(2),
        disk => disk?,
    };
    if call.op == FLUSH {
        return writer::flush(&disk).map(|_| 0);
    }
    let now = super::filetime_now();
    let change = |bytes: usize, f: &mut dyn FnMut(&mut libregstore::Hive<frames::Frames>) -> libregstore::Answer<()>| {
        disk.change(bytes, || writer::flush(&disk), f).map(|_| 0)
    };
    match call.op {
        FIND => {
            let mut out = Vec::new();
            put_entry(&mut out, b"", disk.read(|h| h.find(path))?);
            call.answer(&out[..16]).map(|_| 0)
        }
        GET => {
            let Found::Value { mut bytes } = disk.read(|h| h.find(path))? else { return Err(5) };
            let mut out = Vec::new();
            // Between both looks the value can have become longer or shorter.
            // Size and data belong together, so a longer one is read again.
            loop {
                let wanted = bytes.saturating_sub(call.skip).min(call.room);
                out.clear();
                out.try_reserve_exact(wanted).map_err(|_| 8u32)?;
                out.resize(wanted, 0);
                bytes = disk.read(|h| h.read(path, call.skip, &mut out))?;
                let there = bytes.saturating_sub(call.skip).min(call.room);
                if there <= wanted {
                    out.truncate(there);
                    break;
                }
            }
            call.answer(&out).map(|_| bytes as u64)
        }
        PUT => {
            let data = [call.bytes(0, VALUE)?, call.bytes(1, VALUE)?];
            let size = data[0].len() + data[1].len();
            if size > VALUE {
                return Err(87);
            }
            change(size, &mut |h| h.put(path, [&data[0], &data[1]], call.flags & FRESH != 0, now))
        }
        MAKE => change(0, &mut |h| h.make(path, now)),
        REMOVE => change(0, &mut |h| h.remove(path, now)),
        MOVE => {
            let target = String::from_utf8(call.bytes(0, PATH)?).ok().filter(|p| p.is_ascii()).ok_or(87u32)?;
            let (other, target) = place(&target)?;
            if other != owner {
                return Err(17); // ERROR_NOT_SAME_DEVICE
            }
            change(0, &mut |h| h.rename(path, target.as_bytes(), now))
        }
        KEYS => {
            let after = call.bytes(0, PART)?;
            let all = disk.read(|h| h.keys(path, &after, LIST))?;
            entries(&call, &all, all.len() == LIST)
        }
        VALUES => {
            let mut all = libregstore::Values::default();
            disk.read(|h| h.values_into(path, &mut all))?;
            entries(&call, all.entries.get(call.skip..).unwrap_or(&[]), false)
        }
        _ => Err(87),
    }
}
/// Type and data of a value of the machine, for the kernel itself. The caller
/// has to be somebody who may read it.
pub(super) fn machine_value(path: &str) -> Result<Option<(u32, Vec<u8>)>, u32> {
    const MOST: usize = 16384;
    if !Owner::Machine.permits(false) {
        return Err(5);
    }
    let (owner, path) = place(path)?;
    if owner != Owner::Machine {
        return Err(5);
    }
    let disk = writer::disk(owner)?;
    let mut out = alloc::vec![0; MOST];
    let size = match disk.read(|h| h.read(path.as_bytes(), 0, &mut out)) {
        Err(2 | 3) => return Ok(None),
        size => size?,
    };
    if !(4..=MOST).contains(&size) {
        return Err(13);
    }
    out.truncate(size);
    let data = out.split_off(4);
    Ok(Some((u32::from_le_bytes([out[0], out[1], out[2], out[3]]), data)))
}
/// For programs of Windows
pub(super) fn dispatch(at: u64) -> u64 {
    match serve(at) {
        Ok(value) => value,
        Err(e) => {
            super::write_user_u32(super::last_error_address(), e);
            u64::from(u32::MAX)
        }
    }
}
/// For the parts of WXE that are programs of anyOS: errors have bit 31.
pub(crate) fn native(at: u64) -> u32 {
    match serve(at) {
        Ok(value) => value as u32,
        Err(e) => 1 << 31 | e,
    }
}
