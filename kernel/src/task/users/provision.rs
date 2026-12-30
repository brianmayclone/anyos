// SPDX-License-Identifier: MIT
//! Administrative directory enrollment. Never hold USERS across filesystem I/O.
use super::*;
use crate::fs::{
    file::{FileFlags, FileType},
    vfs::{self, FsError},
};
use alloc::format;
use core::sync::atomic::{AtomicBool, Ordering};

#[allow(dead_code)]
mod syntax {
    use alloc::{vec, vec::Vec};
    include!("../../../../libs/stdlib/src/directory_profile.rs");
}

const DIR: &str = "/System/users/directory";
pub(super) const PASS: &str = "/System/users/passwd";
pub(super) const GROUP: &str = "/System/users/group";
const BACKUP: &str = "/System/users/directory/passwd.previous";
const SECRET: &str = "/System/users/directory/wxe.secret";
const OFF: &str = "!directory-off$";
static BUSY: AtomicBool = AtomicBool::new(false);
/// The list of accounts could not be read completely when the system started.
pub(super) static DAMAGED: AtomicBool = AtomicBool::new(false);
pub(super) struct Guard(#[allow(dead_code)] vfs::enter::Internal);
impl Drop for Guard {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::Release);
    }
}
pub(super) fn begin() -> Option<Guard> {
    if DAMAGED.load(Ordering::Acquire) {
        return None;
    }
    BUSY.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        .ok()
        .map(|_| Guard(vfs::enter::Internal::begin()))
}
pub fn domain(uid: u16) -> Option<String> {
    let entry = lookup_uid(uid)?;
    let value = entry.hash_str();
    let marker = value
        .strip_prefix(OFF)
        .or_else(|| value.strip_prefix("!directory$"))?;
    Some(String::from(marker.split_once('$')?.0))
}
pub fn disabled_profile(uid: u16) -> Option<Vec<u8>> {
    let entry = lookup_uid(uid)?;
    entry.hash_str().strip_prefix(OFF)?;
    checked_profile(&entry)
}

fn missing(path: &str) -> bool {
    matches!(vfs::lstat(path), Err(FsError::NotFound))
}
fn protected(path: &str, kind: FileType) -> bool {
    vfs::lstat(path)
        .is_ok_and(|s| !s.is_symlink && s.uid == 0 && s.file_type == kind && s.mode & 0xEE == 0)
}
fn prepare() -> Option<()> {
    protected(PASS, FileType::Regular).then_some(())?;
    folder()
}
fn folder() -> Option<()> {
    protected("/System/users", FileType::Directory).then_some(())?;
    if missing(DIR) {
        vfs::mkdir_with_mode(DIR, Some(0xF00)).ok()?;
    }
    protected(DIR, FileType::Directory).then_some(())
}
/// The list of accounts, or the copy of it if there is none, and whether it is
/// damaged. Only without both of them the system has no list yet. A damaged
/// copy is never read.
pub(crate) fn stored_accounts() -> (Option<Vec<u8>>, bool) {
    let nothing = match vfs::read_file_to_vec(PASS) {
        Ok(list) => {
            let damaged = !complete(&list);
            return (Some(list), damaged);
        }
        Err(e) => matches!(e, FsError::NotFound),
    };
    if nothing && missing(BACKUP) {
        return (None, false);
    }
    let trusted = protected(DIR, FileType::Directory) && protected(BACKUP, FileType::Regular);
    let copy = trusted.then(|| vfs::read_file_to_vec(BACKUP).ok()).flatten().filter(|list| complete(list));
    let damaged = copy.is_none();
    (copy, damaged)
}

// Set permissions before writing any private bytes. Always verify the staged
// file after syncing it, before publishing it under its canonical name.
fn stage(path: &str, data: &[u8], mode: u16) -> Option<()> {
    if !missing(path) {
        if !protected(path, FileType::Regular) {
            return None;
        }
        vfs::delete(path).ok()?;
    }
    let fd = vfs::open(
        path,
        FileFlags {
            read: false,
            write: true,
            append: false,
            create: true,
            truncate: true,
            sync: true,
        },
    )
    .ok()?;
    let ok = vfs::set_mode(path, mode).is_ok()
        && vfs::write(fd, data).ok() == Some(data.len())
        && vfs::fsync(fd).is_ok();
    vfs::close(fd).ok()?;
    (ok && protected(path, FileType::Regular) && vfs::read_file_to_vec(path).ok()? == data)
        .then_some(())
}
/// Replace a file that only administrators read. The caller has the guard.
pub(super) fn store(path: &str, data: &[u8]) -> Option<()> {
    prepare()?;
    publish(path, data, 0xF00)
}
/// Put the file of accounts or groups in place of the old one, which keeps its
/// rights. After a loss of power there is the old one or the new one. The caller
/// has the guard.
pub(super) fn replace(path: &str, data: &[u8], new: u16) -> bool {
    if vfs::has_overlay() {
        // The installation medium: changes are in memory only, without rights.
        return overwrite(path, data);
    }
    let mode = match vfs::lstat(path) {
        Ok(st) => st.mode,
        Err(FsError::NotFound) => new,
        Err(_) => return false,
    };
    folder().and_then(|_| publish(path, data, mode)).is_some()
}
fn overwrite(path: &str, data: &[u8]) -> bool {
    let flags = FileFlags { read: false, write: true, append: false, create: true, truncate: true, sync: false };
    let Ok(fd) = vfs::open(path, flags) else { return false };
    let whole = vfs::write(fd, data).ok() == Some(data.len());
    vfs::close(fd).is_ok() && whole
}
fn publish(path: &str, data: &[u8], mode: u16) -> Option<()> {
    if !missing(path) && !protected(path, FileType::Regular) {
        return None;
    }
    let tmp = format!("{DIR}/record.tmp");
    stage(&tmp, data, mode)?;
    vfs::rename(&tmp, path).ok()?;
    let st = vfs::lstat(path).ok()?;
    (st.uid == 0 && st.mode == mode && vfs::read_file_to_vec(path).ok()? == data).then_some(())
}

// Preserve comments, local accounts, and unknown fields. Refuse mismatches
// with an externally modified database. Keep a recovery copy across rename.
fn persist(slot: usize, user: UserEntry, create: bool) -> Option<()> {
    let old = vfs::read_file_to_vec(PASS).ok()?;
    let mode = vfs::lstat(PASS).ok()?.mode;
    let mut next = String::new();
    let mut found = false;
    let mut count = 0;
    for line in core::str::from_utf8(&old).ok()?.lines() {
        if !line.trim().is_empty() && !line.trim().starts_with('#') {
            let item = parse_passwd_line(line.trim())?;
            count += 1;
            if item.uid == user.uid {
                if create
                    || found
                    || item.hash_str() != USERS.lock()[slot].hash_str()
                    || item.username_str() != user.username_str()
                {
                    return None;
                }
                found = true;
                continue;
            }
        }
        next.push_str(line);
        next.push('\n');
    }
    if found == create || count != USERS.lock().iter().filter(|u| u.used).count() {
        return None;
    }
    next.push_str(&format!(
        "{}:{}:{}:{}:{}:{}\n",
        user.username_str(),
        user.hash_str(),
        user.uid,
        user.gid,
        user.fullname_str(),
        user.homedir_str()
    ));
    stage(BACKUP, &old, 0x100)?;
    if publish(PASS, next.as_bytes(), mode).is_none() {
        let _ = publish(PASS, &old, mode);
        return None;
    }
    USERS.lock()[slot] = user;
    let _ = vfs::delete(BACKUP);
    Some(())
}

pub fn disable(uid: u16) -> bool {
    let Some(_guard) = begin() else { return false };
    if uid < 1000 || prepare().is_none() {
        return false;
    }
    let Some(slot) = USERS.lock().iter().position(|u| u.used && u.uid == uid) else {
        return false;
    };
    let mut u = USERS.lock()[slot].clone();
    if u.directory_domain().is_none() {
        return false;
    }
    let marker = u.hash_str().replacen("!directory$", OFF, 1);
    copy_str_to_buf(&marker, &mut u.password_hash);
    persist(slot, u, false).is_some()
}

pub fn configure(id: u16, netbios: &str, text: &str) -> Option<u16> {
    use sha2::{Digest, Sha256};
    let _guard = begin()?;
    let name = text.split('|').nth(3)?;
    if name.len() > 31
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"@._-".contains(&b))
        || text.len() > 4096
        || netbios.is_empty()
        || netbios.len() > 15
        || !netbios
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-')
    {
        return None;
    }
    syntax::Profile::parse(text, name)?;
    let create = id == 0;
    let uid = if create { next_uid() } else { id };
    if uid < 1000 || uid == u16::MAX || linux_admin::reserved(name, uid, uid) || GROUPS.lock().iter().any(|g| g.used && g.gid == uid) {
        return None;
    }
    let home = format!("/Users/{name}");
    let path = format!("{DIR}/{uid}.conf");
    let slot = {
        let users = USERS.lock();
        if users.iter().any(|u| {
            u.used
                && (create || u.uid != id)
                && (u.uid == uid
                    || u.gid == uid
                    || u.username_str().eq_ignore_ascii_case(name)
                    || u.homedir_str().eq_ignore_ascii_case(&home))
        }) {
            return None;
        }
        users.iter().position(|u| {
            if create {
                !u.used
            } else {
                u.used && u.uid == id
            }
        })?
    };
    let mut user = USERS.lock()[slot].clone();
    let old = if create {
        if !missing(&home) || !missing(&path) || !protected("/Users", FileType::Directory) {
            return None;
        }
        user.used = true;
        user.uid = uid;
        user.gid = uid;
        copy_str_to_buf(name, &mut user.username);
        copy_str_to_buf(name, &mut user.fullname);
        copy_str_to_buf(&home, &mut user.homedir);
        None
    } else {
        if user.username_str() != name || domain(uid)?.as_str() != netbios {
            return None;
        }
        let data = checked_profile(&user)?;
        let previous = core::str::from_utf8(&data).ok()?;
        for i in [0, 5] {
            if !previous
                .split('|')
                .nth(i)?
                .eq_ignore_ascii_case(text.split('|').nth(i)?)
            {
                return None;
            }
        }
        Some(data)
    };
    prepare()?;
    let marker = format!("!directory${netbios}${:x}", Sha256::digest(text.as_bytes()));
    copy_str_to_buf(&marker, &mut user.password_hash);
    if create {
        vfs::mkdir_with_mode(&home, Some(0xF00)).ok()?;
    }
    let result = (|| {
        if create {
            vfs::set_mode(&home, 0xF00).ok()?;
            vfs::set_owner(&home, uid, uid).ok()?;
            let st = vfs::lstat(&home).ok()?;
            if (st.uid, st.gid, st.mode) != (uid, uid, 0xF00) {
                return None;
            }
        }
        publish(&path, text.as_bytes(), 0x100)?;
        persist(slot, user, create)?;
        Some(uid)
    })();
    if result.is_none() {
        if let Some(data) = old {
            let _ = publish(&path, &data, 0x100);
        } else {
            let _ = vfs::delete(&path);
            let _ = vfs::delete(&home);
        }
    }
    result
}

// Older images granted 0xFFF to all of these paths. Narrow access before
// starting user processes. Never follow a link or relax a custom mode.
pub(super) fn protect_database() {
    for (path, kind, mask) in [
        ("/System/users", FileType::Directory, 0xF11),
        (PASS, FileType::Regular, 0xF00),
        (GROUP, FileType::Regular, 0xF11),
        (DIR, FileType::Directory, 0xF00),
        ("/Users", FileType::Directory, 0xF11),
    ] {
        if let Ok(st) = vfs::lstat(path) {
            if st.uid == 0 && !st.is_symlink && st.file_type == kind && st.mode & mask != st.mode {
                let _ = vfs::set_mode(path, st.mode & mask);
            }
        }
    }
    let _ = keep_apart("/Users/Shared");
}

/// Everyone may put something into a shared folder, but only the owner may
/// delete or rename it there, as in `/tmp` of other systems. Images create the
/// folder without this. Rights that somebody chose stay.
pub(crate) fn keep_apart(path: &str) -> Result<(), FsError> {
    use crate::fs::permissions::posix;
    let Ok(st) = vfs::lstat(path) else { return Ok(()) };
    let open = st.mode == 0xFFF || st.mode == posix::encode(0o777, true);
    if st.uid != 0 || !open || st.is_symlink || st.file_type != FileType::Directory {
        return Ok(());
    }
    vfs::set_mode(path, posix::encode(0o1777, true))
}

/// The folders of accounts that come with an image belong to nobody and are
/// open to all. Give each to its account.
pub(super) fn claim_homes() {
    for slot in 0..MAX_USERS {
        let user = USERS.lock()[slot].clone();
        let home = user.homedir_str();
        if !user.used || user.uid < 1000 || !home.strip_prefix("/Users/").is_some_and(|n| !n.is_empty() && !n.contains('/')) {
            continue;
        }
        if let Err(e) = claim_home(home, user.uid, user.gid) {
            crate::serial_println!("  users: the folder of uid {} stays without owner: {:?}", user.uid, e);
        }
    }
}

/// The folder of a new account
pub(crate) fn make_home(home: &str, uid: u16, gid: u16) {
    let docs = alloc::format!("{home}/Documents");
    for folder in [home, &docs] {
        let _ = vfs::mkdir_with_mode(folder, Some(0xF00));
        // It may have been there already.
        let _ = vfs::set_mode(folder, 0xF00);
        let _ = vfs::set_owner(folder, uid, gid);
    }
}

/// Folders with an owner stay as they are. One that is closed but has no
/// owner yet was left behind when the computer stopped between the two steps.
pub(crate) fn claim_home(home: &str, uid: u16, gid: u16) -> Result<(), FsError> {
    let Ok(st) = vfs::lstat(home) else { return Ok(()) };
    if (st.uid, st.mode) == (uid, 0xFF0) && !st.is_symlink {
        // Earlier versions made it so, also for the group.
        return vfs::set_mode(home, 0xF00);
    }
    if st.uid != 0 || !matches!(st.mode, 0xFFF | 0xF00) || st.is_symlink || st.file_type != FileType::Directory {
        return Ok(());
    }
    vfs::set_mode(home, 0xF00)?;
    vfs::set_owner(home, uid, gid)
}

/// Stage inactive profile generations, then switch all bindings in one
/// passwd replacement. A failed stage leaves every previous digest valid.
pub fn sync_rights(request: &str) -> Option<u32> {
    use sha2::{Digest, Sha256};
    let _guard = begin()?;
    let fields = request.split('\0').collect::<Vec<_>>();
    let &[dns, domain, dc, pin, suffix] = fields.as_slice() else {
        return None;
    };
    if [dns, domain, dc, pin]
        .iter()
        .any(|s| s.is_empty() || s.contains('|') || s.chars().any(char::is_control))
        || pin.len() != 64
        || !pin.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return None;
    }
    let mut allow = None;
    let mut deny = None;
    for part in suffix.strip_prefix('|')?.split('|') {
        match part {
            _ if part.starts_with("allow=") && allow.is_none() => allow = Some(part),
            _ if part.starts_with("deny=") && deny.is_none() => deny = Some(part),
            _ => return None,
        }
    }
    if suffix.chars().any(char::is_control) {
        return None;
    }
    prepare()?;
    let mut changes = Vec::new();
    for slot in 0..MAX_USERS {
        let user = USERS.lock()[slot].clone();
        if !user.used
            || !user
                .directory_domain()
                .is_some_and(|d| d.eq_ignore_ascii_case(domain))
            || !user
                .username_str()
                .split_once('@')
                .is_some_and(|(_, d)| d.eq_ignore_ascii_case(dns))
        {
            continue;
        }
        let bytes = checked_profile(&user)?;
        let text = core::str::from_utf8(&bytes).ok()?;
        let mut parts = text.trim_end_matches('\n').split('|');
        if parts.next()? != "ad"
            || !parts.next()?.eq_ignore_ascii_case(dc)
            || !parts.next()?.eq_ignore_ascii_case(pin)
        {
            continue;
        }
        syntax::Profile::parse(text, user.username_str())?;
        let mut next = text
            .trim_end_matches('\n')
            .split('|')
            .filter(|s| {
                !(allow.is_some() && s.starts_with("allow=")
                    || deny.is_some() && s.starts_with("deny="))
            })
            .collect::<Vec<_>>()
            .join("|");
        next.push_str(suffix);
        if text.ends_with('\n') {
            next.push('\n');
        }
        if next.len() > 4096 {
            return None;
        }
        syntax::Profile::parse(&next, user.username_str())?;
        if next == text {
            continue;
        }
        let digest = user.hash_str().rsplit_once('$')?.1;
        let primary = format!("{DIR}/{}.conf", user.uid);
        let path = if read_profile(&primary, digest).is_some() {
            format!("{DIR}/{}.policy.conf", user.uid)
        } else {
            primary
        };
        let marker = format!(
            "!directory${}${:x}",
            user.directory_domain()?,
            Sha256::digest(next.as_bytes())
        );
        changes.push((slot, user, path, next, marker));
    }
    if changes.is_empty() {
        return Some(0);
    }
    let old = vfs::read_file_to_vec(PASS).ok()?;
    let mode = vfs::lstat(PASS).ok()?.mode;
    let mut next = String::new();
    let mut seen = [false; MAX_USERS];
    for line in core::str::from_utf8(&old).ok()?.lines() {
        let mut output = String::from(line);
        if !line.trim().is_empty() && !line.trim().starts_with('#') {
            let item = parse_passwd_line(line.trim())?;
            if let Some((slot, user, _, _, marker)) =
                changes.iter().find(|(_, u, _, _, _)| u.uid == item.uid)
            {
                if seen[*slot]
                    || item.hash_str() != user.hash_str()
                    || item.username_str() != user.username_str()
                    || item.gid != user.gid
                    || item.homedir_str() != user.homedir_str()
                {
                    return None;
                }
                seen[*slot] = true;
                output = line.replacen(user.hash_str(), marker, 1);
            }
        }
        next.push_str(&output);
        next.push('\n');
    }
    for (slot, _, path, profile, _) in &changes {
        if !seen[*slot] {
            return None;
        }
        publish(path, profile.as_bytes(), 0x100)?;
    }
    stage(BACKUP, &old, 0x100)?;
    if publish(PASS, next.as_bytes(), mode).is_none() {
        let _ = publish(PASS, &old, mode);
        return None;
    }
    {
        let mut users = USERS.lock();
        for (slot, _, _, _, marker) in &changes {
            copy_str_to_buf(marker, &mut users[*slot].password_hash);
        }
    }
    let _ = vfs::delete(BACKUP);
    Some(changes.len() as u32)
}

/// The system secret behind the per-user keys of the Windows layer. Only root
/// can read the file, and an unprotected one is never used.
pub fn secret() -> Option<[u8; 32]> {
    let _internal = vfs::enter::Internal::begin();
    if !protected(DIR, FileType::Directory) || !protected(SECRET, FileType::Regular) {
        return None;
    }
    vfs::read_file_to_vec(SECRET).ok()?.try_into().ok()
}
/// Create the secret while only the kernel runs, so that the new file never
/// belongs to another user.
pub(super) fn ensure_secret() {
    if prepare().is_none() || !missing(SECRET) {
        return;
    }
    let mut value = [0u8; 32];
    if crate::crypto::random::fill_from_rng(&mut value) != value.len()
        || publish(SECRET, &value, 0xF00).is_none()
    {
        crate::serial_println!("  users: no system secret, protected Windows data is unavailable");
    }
}
