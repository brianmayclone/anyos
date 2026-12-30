// SPDX-License-Identifier: MIT
//! The first account of a new installation. The guided start makes it before
//! anybody has signed in, and it is an administrator.
use super::*;
use crate::fs::{file::FileType, vfs::{self, FsError}};
use alloc::format;

pub(crate) use libuserdirs::account_name as names;

/// The installer of this version writes `v2`. Computers that were set up
/// before have `v1` or nothing and never see the guided start for this.
const WANTED: &str = "/System/settings/introduction";
const ADMINISTRATORS: u16 = 0;
/// Only the account itself and root
const PRIVATE: u16 = 0xF00;

/// Whether the guided start has to make an account: there is none for a person.
pub fn needed() -> bool {
    fresh(&vfs::read_file_to_vec(WANTED).unwrap_or_default()) && !USERS.lock().iter().any(|u| u.used && u.uid >= 1000)
}

pub(crate) fn fresh(marker: &[u8]) -> bool {
    marker.trim_ascii() == b"v2"
}

/// Whether somebody else than root can sign in here and manage the computer.
/// As long as this is false, root has to be on the login screen.
pub fn administrator_exists() -> bool {
    administrator().is_some()
}

/// The first of them, whose name the question for an administrator suggests.
pub fn administrator() -> Option<u16> {
    let users: Vec<u16> = USERS.lock().iter()
        .filter(|u| u.used && u.uid >= 1000 && !u.hash_str().starts_with('!') && !u.hash_str().is_empty())
        .map(|u| u.uid).collect();
    users.into_iter().filter(|&uid| lookup_gid_for_uid(uid) == ADMINISTRATORS || is_member(uid, ADMINISTRATORS)).min()
}

/// Make the account. `passwd` is written last: before that there is no
/// account, afterwards it is complete. What a loss of power leaves behind is
/// an empty folder and a name in the group, which the next attempt replaces.
/// One guard holds for all of it, so there is never a second first account.
pub fn create(username: &str, password: &str, fullname: &str) -> Option<u16> {
    let _guard = provision::begin()?;
    if !needed() || password.is_empty() || !names::valid_full(fullname) || !names::valid(username) || names::reserved(username) {
        return None;
    }
    let home = format!("/Users/{username}");
    clear_rest(&home)?;
    let uid = next_uid();
    if uid == 0 || GROUPS.lock().iter().any(|g| g.used && g.name_str() == username) {
        return None;
    }
    // Without an owner until it is closed, see `provision::claim_home`
    vfs::mkdir_with_mode(&home, Some(PRIVATE)).ok()?;
    vfs::set_owner(&home, uid, uid).ok()?;
    join_administrators(username)?;
    insert_user(username, password, uid, uid, fullname, &home).then_some(uid)
}

/// Put the name into the group of administrators and take out names without an
/// account, so that nobody who gets such a name later inherits the rights.
fn join_administrators(username: &str) -> Option<()> {
    let slot = GROUPS.lock().iter().position(|g| g.used && g.gid == ADMINISTRATORS)?;
    let mut group = GROUPS.lock()[slot].clone();
    let count = keep_members(&mut group, |name| lookup_username(name).is_some());
    copy_str_to_buf(username, group.members.get_mut(count)?);
    group.member_count = count as u8 + 1;
    put_group(slot, group).then_some(())
}

/// Take out the members that `keep` refuses. Returns how many are left.
fn keep_members(group: &mut GroupEntry, keep: impl Fn(&str) -> bool) -> usize {
    let old = core::mem::replace(&mut group.members, GroupEntry::empty().members);
    let mut count = 0;
    for member in &old[..group.member_count as usize] {
        let name = member.split(|b| *b == 0).next().unwrap_or(&[]);
        if core::str::from_utf8(name).is_ok_and(&keep) {
            group.members[count] = *member;
            count += 1;
        }
    }
    group.member_count = count as u8;
    count
}

/// Groups hold names. A name without an account leaves all of them, so that
/// the next account with it does not get the rights of the last one. The
/// caller has the guard of `provision`.
pub(super) fn leave_groups(username: &str) -> bool {
    let listed = |group: &GroupEntry| {
        let mut rest = group.clone();
        group.used && keep_members(&mut rest, |name| name != username) != group.member_count as usize
    };
    loop {
        let found = GROUPS.lock().iter().enumerate().find(|(_, g)| listed(g)).map(|(n, g)| (n, g.clone()));
        let Some((slot, mut group)) = found else { return true };
        keep_members(&mut group, |name| name != username);
        if !put_group(slot, group) {
            return false;
        }
    }
}

/// A group as older versions left it, with a name that may have no account
#[cfg(feature = "kunit")]
pub(crate) fn old_group(gid: u16, members: &[&str]) {
    if let Some(group) = GROUPS.lock().iter_mut().find(|g| g.used && g.gid == gid) {
        for (slot, name) in group.members.iter_mut().zip(members) {
            copy_str_to_buf(name, slot);
        }
        group.member_count = members.len() as u8;
    }
}

/// Older versions left the names of deleted accounts in the groups. Take them
/// out at the start, unless not all accounts are known.
pub(crate) fn leave_orphans() {
    if USERS.lock().iter().all(|u| u.used) {
        return;
    }
    let Some(_guard) = provision::begin() else { return };
    loop {
        let named = |member: &[u8; 32]| {
            let name = member.split(|b| *b == 0).next().and_then(|n| core::str::from_utf8(n).ok());
            name.filter(|n| lookup_username(n).is_none()).map(alloc::string::String::from)
        };
        let orphan = GROUPS.lock().iter().filter(|g| g.used)
            .find_map(|g| g.members[..g.member_count as usize].iter().find_map(named));
        let Some(name) = orphan else { return };
        if !leave_groups(&name) {
            return;
        }
    }
}

/// There must be no folder with this name. An empty one that belongs to no
/// account is the rest of an attempt that did not get to the end: it goes, and
/// its number stays used. A folder of somebody else is never taken over.
fn clear_rest(home: &str) -> Option<()> {
    let st = match vfs::lstat(home) {
        Err(FsError::NotFound) => return Some(()),
        other => other.ok()?,
    };
    let nobody = st.uid == 0 || (st.uid >= 1000 && lookup_uid(st.uid).is_none());
    let rest = !st.is_symlink && st.file_type == FileType::Directory && st.mode == PRIVATE && nobody;
    if !rest || !vfs::read_dir(home).ok()?.is_empty() || (st.uid != 0 && !numbers::retire(st.uid)) {
        return None;
    }
    vfs::delete(home).ok()
}
