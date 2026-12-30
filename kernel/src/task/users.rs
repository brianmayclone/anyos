//! User and group database for the kernel.
//!
//! Stores user/group entries parsed from `/System/users/passwd` and `/System/users/group`.
//! Provides authentication via salted PBKDF2-HMAC-SHA256 password hashing.

pub mod driver_visit;
pub mod linux_admin;
mod numbers;
mod profile_digest;
mod provision;
pub mod windows_setup;
pub use numbers::next_uid;
#[cfg(feature = "kunit")]
pub(crate) use numbers::{after as number_after, parse as parse_highest};
pub use provision::secret as system_secret;
pub use provision::{configure, disable, disabled_profile, domain, sync_rights};
pub(crate) use provision::make_home;
#[cfg(feature = "kunit")]
pub(crate) use provision::{claim_home, keep_apart};
use crate::sync::spinlock::Spinlock;
use alloc::string::String;
use alloc::vec::Vec;

/// Maximum number of users supported.
const MAX_USERS: usize = 16;
/// Maximum number of groups supported.
const MAX_GROUPS: usize = 16;
/// Maximum members per group.
const MAX_GROUP_MEMBERS: usize = 8;

/// A user entry parsed from `/System/users/passwd`.
#[derive(Clone)]
pub struct UserEntry {
    pub username: [u8; 32],
    pub password_hash: [u8; 160], // Encoded password record + null terminator
    pub uid: u16,
    pub gid: u16,
    pub fullname: [u8; 64],
    pub homedir: [u8; 64],
    pub used: bool,
}

impl UserEntry {
    const fn empty() -> Self {
        UserEntry {
            username: [0u8; 32],
            password_hash: [0u8; 160],
            uid: 0,
            gid: 0,
            fullname: [0u8; 64],
            homedir: [0u8; 64],
            used: false,
        }
    }

    pub fn username_str(&self) -> &str {
        let len = self.username.iter().position(|&b| b == 0).unwrap_or(32);
        core::str::from_utf8(&self.username[..len]).unwrap_or("")
    }

    pub fn fullname_str(&self) -> &str {
        let len = self.fullname.iter().position(|&b| b == 0).unwrap_or(64);
        core::str::from_utf8(&self.fullname[..len]).unwrap_or("")
    }

    pub fn homedir_str(&self) -> &str {
        let len = self.homedir.iter().position(|&b| b == 0).unwrap_or(64);
        core::str::from_utf8(&self.homedir[..len]).unwrap_or("/")
    }

    pub fn directory_domain(&self) -> Option<&str> {
        let marker = self.hash_str().strip_prefix("!directory$")?;
        let (domain, digest) = marker.split_once('$')?;
        if domain.is_empty() || domain.len() > 15 || digest.len() != 64 ||
            !domain.bytes().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'-') {
            return None;
        }
        Some(domain)
    }

    fn hash_str(&self) -> &str {
        let len = self
            .password_hash
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(160);
        core::str::from_utf8(&self.password_hash[..len]).unwrap_or("")
    }
}

/// A group entry parsed from `/System/users/group`.
#[derive(Clone)]
pub struct GroupEntry {
    pub name: [u8; 32],
    pub gid: u16,
    pub members: [[u8; 32]; MAX_GROUP_MEMBERS],
    pub member_count: u8,
    pub used: bool,
}

impl GroupEntry {
    const fn empty() -> Self {
        GroupEntry {
            name: [0u8; 32],
            gid: 0,
            members: [[0u8; 32]; MAX_GROUP_MEMBERS],
            member_count: 0,
            used: false,
        }
    }

    pub fn name_str(&self) -> &str {
        let len = self.name.iter().position(|&b| b == 0).unwrap_or(32);
        core::str::from_utf8(&self.name[..len]).unwrap_or("")
    }
}

static USERS: Spinlock<[UserEntry; MAX_USERS]> = Spinlock::new({
    const E: UserEntry = UserEntry::empty();
    [E; MAX_USERS]
});

static GROUPS: Spinlock<[GroupEntry; MAX_GROUPS]> = Spinlock::new({
    const E: GroupEntry = GroupEntry::empty();
    [E; MAX_GROUPS]
});

fn copy_str_to_buf(src: &str, dst: &mut [u8]) {
    let len = src.len().min(dst.len() - 1);
    dst[..len].copy_from_slice(&src.as_bytes()[..len]);
    dst[len] = 0;
}

/// Initialize the user and group databases from `/System/users/passwd` and `/System/users/group`.
/// Should be called after VFS is available.
pub fn init() {
    provision::protect_database();
    provision::ensure_secret();
    crate::serial_verbose_println!("  Initializing user database...");

    // Parse passwd file
    if let Ok(data) = crate::fs::vfs::read_file_to_vec("/System/users/passwd").or_else(|_| provision::recovery()) {
        if let Ok(text) = core::str::from_utf8(&data) {
            let mut users = USERS.lock();
            let mut idx = 0;
            for line in text.split('\n') {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                if idx >= MAX_USERS {
                    break;
                }
                if let Some(entry) = parse_passwd_line(line) {
                    users[idx] = entry;
                    idx += 1;
                }
            }
            crate::serial_verbose_println!("    Loaded {} user(s)", idx);
        }
    } else {
        // No passwd file — create default root user in memory
        crate::serial_verbose_println!("    No passwd file found, creating default root user");
        let mut users = USERS.lock();
        let mut entry = UserEntry::empty();
        copy_str_to_buf("root", &mut entry.username);
        // Empty password hash = no password
        entry.uid = 0;
        entry.gid = 0;
        copy_str_to_buf("System Administrator", &mut entry.fullname);
        copy_str_to_buf(libuserdirs::ROOT_HOME, &mut entry.homedir);
        entry.used = true;
        users[0] = entry;
    }

    provision::claim_homes();

    // Parse group file
    if let Ok(data) = crate::fs::vfs::read_file_to_vec("/System/users/group") {
        if let Ok(text) = core::str::from_utf8(&data) {
            let mut groups = GROUPS.lock();
            let mut idx = 0;
            for line in text.split('\n') {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                if idx >= MAX_GROUPS {
                    break;
                }
                if let Some(entry) = parse_group_line(line) {
                    groups[idx] = entry;
                    idx += 1;
                }
            }
            crate::serial_verbose_println!("    Loaded {} group(s)", idx);
        }
    } else {
        crate::serial_verbose_println!("    No group file found, creating default root group");
        let mut groups = GROUPS.lock();
        let mut entry = GroupEntry::empty();
        copy_str_to_buf("root", &mut entry.name);
        entry.gid = 0;
        copy_str_to_buf("root", &mut entry.members[0]);
        entry.member_count = 1;
        entry.used = true;
        groups[0] = entry;
    }
    windows_setup::find_other_owner();
    driver_visit::find_other_owner();
    linux_admin::find_other_owner();
}

/// Parse a passwd line: `username:password_record:uid:gid:fullname:homedir`
fn parse_passwd_line(line: &str) -> Option<UserEntry> {
    let parts: Vec<&str> = line.splitn(6, ':').collect();
    if parts.len() < 6 {
        return None;
    }
    let uid: u16 = parts[2].parse().ok()?;
    let gid: u16 = parts[3].parse().ok()?;

    let mut entry = UserEntry::empty();
    copy_str_to_buf(parts[0], &mut entry.username);
    copy_str_to_buf(parts[1], &mut entry.password_hash);
    entry.uid = uid;
    entry.gid = gid;
    copy_str_to_buf(parts[4], &mut entry.fullname);
    copy_str_to_buf(libuserdirs::Account::home_of(uid, parts[5]), &mut entry.homedir);
    entry.used = true;
    Some(entry)
}

/// Parse a group line: `groupname:gid:member1,member2,...`
fn parse_group_line(line: &str) -> Option<GroupEntry> {
    let parts: Vec<&str> = line.splitn(3, ':').collect();
    if parts.len() < 2 {
        return None;
    }
    let gid: u16 = parts[1].parse().ok()?;

    let mut entry = GroupEntry::empty();
    copy_str_to_buf(parts[0], &mut entry.name);
    entry.gid = gid;

    if parts.len() >= 3 && !parts[2].is_empty() {
        let mut count = 0;
        for member in parts[2].split(',') {
            let member = member.trim();
            if !member.is_empty() && count < MAX_GROUP_MEMBERS {
                copy_str_to_buf(member, &mut entry.members[count]);
                count += 1;
            }
        }
        entry.member_count = count as u8;
    }
    entry.used = true;
    Some(entry)
}

/// Authenticate a user by username and password.
/// Returns `Some((uid, gid))` on success, `None` on failure.
pub fn authenticate(username: &str, password: &str) -> Option<(u16, u16)> {
    let mut result = None;
    let mut upgrade = None;

    {
        let users = USERS.lock();
        for user in users.iter() {
            if !user.used {
                continue;
            }
            if user.username_str() != username {
                continue;
            }

            let stored_hash = user.hash_str();
            // Directory records are never passwords, even if a local verifier changes.
            if stored_hash.starts_with("!directory") { return None; }
            if crate::crypto::password::verify_password(password, stored_hash) {
                if crate::crypto::password::needs_rehash(stored_hash) && !password.is_empty() {
                    upgrade = Some(String::from(username));
                }
                result = Some((user.uid, user.gid));
            }
            break;
        }
    }

    if let Some(ref username) = upgrade {
        let upgraded = crate::crypto::password::hash_password(password);
        if update_password_hash(username, &upgraded) {
            crate::serial_verbose_println!(
                "  AUTH: upgraded legacy password hash for '{}'",
                username
            );
        }
    }

    result
}

/// Only administrator-provisioned, unique non-privileged identities may use LDAPS.
/// The boot database binds a UID to a particular profile, including its TLS pin.
pub fn directory_profile(uid: u16) -> Option<Vec<u8>> {
    let entry = lookup_uid(uid)?;
    entry.directory_domain()?;
    checked_profile(&entry)
}

fn checked_profile(entry: &UserEntry) -> Option<Vec<u8>> {
    let _internal = crate::fs::vfs::enter::Internal::begin();
    let uid = entry.uid;
    if uid < 1000 || uid == u16::MAX || entry.gid != uid { return None; }
    let digest = entry.hash_str().rsplit_once('$')?.1;
    let name = entry.username_str();
    if digest.len() != 64 || !name.contains('@') ||
        !name.bytes().all(|b| b.is_ascii_alphanumeric() || b"@._-".contains(&b)) {
        return None;
    }
    let home = alloc::format!("/Users/{}", name);
    if entry.homedir_str() != home { return None; }
    {
        let users = USERS.lock();
        if users.iter().filter(|u| u.used && (u.uid == uid || u.gid == uid
            || u.username_str().eq_ignore_ascii_case(name)
            || u.homedir_str().eq_ignore_ascii_case(&home))).count() != 1 {
            return None;
        }
    }
    let st = crate::fs::vfs::lstat(&home).ok()?;
    if st.file_type != crate::fs::file::FileType::Directory || st.is_symlink ||
        (st.uid, st.gid, st.mode) != (uid, uid, 0xF00) { return None; }
    let path = alloc::format!("/System/users/directory/{}.conf", uid);
    // During a policy transaction the passwd digest selects one of two
    // immutable generations. Only the matching file can authorize login.
    read_profile(&path, digest).or_else(|| {
        read_profile(&alloc::format!("/System/users/directory/{}.policy.conf", uid), digest)
    })
}

fn read_profile(path: &str, digest: &str) -> Option<Vec<u8>> {
    let st = crate::fs::vfs::lstat(path).ok()?;
    if st.size > 4096 || st.uid != 0 || st.is_symlink ||
        st.file_type != crate::fs::file::FileType::Regular || st.mode & 0xEE != 0 { return None; }
    let bytes = crate::fs::vfs::read_file_to_vec(&path).ok()?;
    if bytes.len() > 4096 || !profile_digest::matches(&bytes, digest) {
        return None;
    }
    Some(bytes)
}

/// Look up a user by UID.
pub fn lookup_uid(uid: u16) -> Option<UserEntry> {
    let users = USERS.lock();
    for user in users.iter() {
        if user.used && user.uid == uid {
            return Some(user.clone());
        }
    }
    None
}

/// The user with the home folder `/Users/NAME`.
pub(crate) fn owner_of_home(name: &str) -> Option<u16> {
    let users = USERS.lock();
    let mut used = users.iter().filter(|user| user.used);
    used.find(|user| user.homedir_str().strip_prefix("/Users/").is_some_and(|home| home.eq_ignore_ascii_case(name))).map(|user| user.uid)
}

/// Look up the primary gid for a given uid. An unknown account has a group of
/// its own: group 0 stands for administrators.
pub fn lookup_gid_for_uid(uid: u16) -> u16 {
    lookup_uid(uid).map_or(uid, |entry| entry.gid)
}

/// Look up a user by username.
pub fn lookup_username(name: &str) -> Option<UserEntry> {
    let users = USERS.lock();
    for user in users.iter() {
        if user.used && user.username_str() == name {
            return Some(user.clone());
        }
    }
    None
}

/// Add a new user to the database. Returns true on success.
pub fn add_user(
    username: &str,
    password: &str,
    uid: u16,
    gid: u16,
    fullname: &str,
    homedir: &str,
) -> bool {
    if windows_setup::reserved(username, uid, gid) || driver_visit::reserved(username, uid, gid)
        || linux_admin::reserved(username, uid, gid) { return false; }
    let Some(_guard) = provision::begin() else { return false; };
    let mut users = USERS.lock();

    // Check for duplicate username or uid
    for user in users.iter() {
        if user.used && (user.username_str() == username || user.uid == uid
            || (user.hash_str().starts_with("!directory") && (user.username_str().eq_ignore_ascii_case(username)
                || user.homedir_str().eq_ignore_ascii_case(homedir) || user.gid == gid))) {
            return false;
        }
    }

    // Find empty slot
    let slot = match users.iter_mut().find(|u| !u.used) {
        Some(s) => s,
        None => return false,
    };

    let password_hash = crate::crypto::password::hash_password(password);
    copy_str_to_buf(username, &mut slot.username);
    copy_str_to_buf(&password_hash, &mut slot.password_hash);
    slot.uid = uid;
    slot.gid = gid;
    copy_str_to_buf(fullname, &mut slot.fullname);
    copy_str_to_buf(homedir, &mut slot.homedir);
    slot.used = true;

    // Persist to disk (drop lock first to avoid nested lock)
    drop(users);
    persist_passwd();
    true
}

/// Remove a user by UID. Returns true on success.
pub fn remove_user(uid: u16) -> bool {
    let Some(_guard) = provision::begin() else { return false; };
    if uid == 0 {
        return false; // Cannot remove root
    }
    let removable = USERS.lock().iter().any(|u| u.used && u.uid == uid && !u.hash_str().starts_with("!directory"));
    if !removable || !numbers::retire(uid) {
        return false;
    }
    let mut users = USERS.lock();
    for user in users.iter_mut() {
        if user.used && user.uid == uid {
            if user.hash_str().starts_with("!directory") { return false; }
            *user = UserEntry::empty();
            drop(users);
            persist_passwd();
            return true;
        }
    }
    false
}

/// Change a user's password. Returns true on success.
pub fn change_password(username: &str, new_password: &str) -> bool {
    let new_hash = crate::crypto::password::hash_password(new_password);
    update_password_hash(username, &new_hash)
}

fn update_password_hash(username: &str, new_hash: &str) -> bool {
    let Some(_guard) = provision::begin() else { return false; };
    let mut users = USERS.lock();
    for user in users.iter_mut() {
        if user.used && user.username_str() == username {
            if user.hash_str().starts_with("!directory") { return false; }
            copy_str_to_buf(new_hash, &mut user.password_hash);
            drop(users);
            persist_passwd();
            return true;
        }
    }
    false
}

/// Add a new group. Returns true on success.
pub fn add_group(name: &str, gid: u16) -> bool {
    if windows_setup::reserved(name, gid, gid) || driver_visit::reserved(name, gid, gid)
        || linux_admin::reserved(name, gid, gid) { return false; }
    let Some(_guard) = provision::begin() else { return false; };
    let mut groups = GROUPS.lock();
    for group in groups.iter() {
        if group.used && (group.name_str() == name || group.gid == gid) {
            return false;
        }
    }
    let slot = match groups.iter_mut().find(|g| !g.used) {
        Some(s) => s,
        None => return false,
    };
    copy_str_to_buf(name, &mut slot.name);
    slot.gid = gid;
    slot.member_count = 0;
    slot.used = true;
    drop(groups);
    persist_group();
    true
}

/// Remove a group by GID. Returns true on success.
pub fn remove_group(gid: u16) -> bool {
    let Some(_guard) = provision::begin() else { return false; };
    if gid == 0 {
        return false; // Cannot remove root group
    }
    let mut groups = GROUPS.lock();
    for group in groups.iter_mut() {
        if group.used && group.gid == gid {
            *group = GroupEntry::empty();
            drop(groups);
            persist_group();
            return true;
        }
    }
    false
}

/// Check if a user (by uid) is a member of a group (by gid).
pub fn is_member(uid: u16, gid: u16) -> bool {
    // Look up user's username
    let username = {
        let users = USERS.lock();
        let mut found = [0u8; 32];
        let mut found_any = false;
        for user in users.iter() {
            if user.used && user.uid == uid {
                found = user.username;
                found_any = true;
                break;
            }
        }
        if !found_any {
            return false;
        }
        found
    };
    let username_len = username.iter().position(|&b| b == 0).unwrap_or(32);
    let username_str = core::str::from_utf8(&username[..username_len]).unwrap_or("");

    let groups = GROUPS.lock();
    for group in groups.iter() {
        if !group.used || group.gid != gid {
            continue;
        }
        for i in 0..group.member_count as usize {
            let mlen = group.members[i].iter().position(|&b| b == 0).unwrap_or(32);
            if let Ok(mstr) = core::str::from_utf8(&group.members[i][..mlen]) {
                if mstr == username_str {
                    return true;
                }
            }
        }
    }
    false
}

/// List all users into a buffer. Returns bytes written.
/// Format: "uid:username:fullname\n" per user.
pub fn list_users(buf: &mut [u8]) -> usize {
    let users = USERS.lock();
    let mut written = 0;
    for user in users.iter() {
        if !user.used {
            continue;
        }
        let line = alloc::format!(
            "{}:{}:{}\n",
            user.uid,
            user.username_str(),
            user.fullname_str()
        );
        let bytes = line.as_bytes();
        if written + bytes.len() > buf.len() {
            break;
        }
        buf[written..written + bytes.len()].copy_from_slice(bytes);
        written += bytes.len();
    }
    written
}

/// List all groups into a buffer. Returns bytes written.
/// Format: "gid:groupname\n" per group.
pub fn list_groups(buf: &mut [u8]) -> usize {
    let groups = GROUPS.lock();
    let mut written = 0;
    for group in groups.iter() {
        if !group.used {
            continue;
        }
        let line = alloc::format!("{}:{}\n", group.gid, group.name_str());
        let bytes = line.as_bytes();
        if written + bytes.len() > buf.len() {
            break;
        }
        buf[written..written + bytes.len()].copy_from_slice(bytes);
        written += bytes.len();
    }
    written
}

/// Get username for a given UID. Returns bytes written to buf (0 if not found).
pub fn get_username(uid: u16, buf: &mut [u8]) -> usize {
    let users = USERS.lock();
    for user in users.iter() {
        if user.used && user.uid == uid {
            let name = user.username_str();
            let len = name.len().min(buf.len());
            buf[..len].copy_from_slice(&name.as_bytes()[..len]);
            return len;
        }
    }
    for (own, name) in [(windows_setup::UID, windows_setup::NAME), (driver_visit::UID, driver_visit::NAME), (linux_admin::UID, linux_admin::NAME)] {
        if uid == own {
            let len = name.len().min(buf.len());
            buf[..len].copy_from_slice(&name.as_bytes()[..len]);
            return len;
        }
    }
    0
}

/// Write the current user database to `/System/users/passwd`.
fn persist_passwd() {
    let users = USERS.lock();
    let mut content = alloc::string::String::new();
    for user in users.iter() {
        if !user.used {
            continue;
        }
        content.push_str(user.username_str());
        content.push(':');
        content.push_str(user.hash_str());
        content.push(':');
        // Use a simple integer-to-string conversion
        let mut uid_buf = [0u8; 8];
        let uid_str = format_u16(user.uid, &mut uid_buf);
        content.push_str(uid_str);
        content.push(':');
        let mut gid_buf = [0u8; 8];
        let gid_str = format_u16(user.gid, &mut gid_buf);
        content.push_str(gid_str);
        content.push(':');
        content.push_str(user.fullname_str());
        content.push(':');
        content.push_str(user.homedir_str());
        content.push('\n');
    }
    drop(users);

    // Write to VFS
    if let Ok(fd) = crate::fs::vfs::open(
        "/System/users/passwd",
        crate::fs::file::FileFlags {
            read: false,
            write: true,
            append: false,
            create: true,
            truncate: true,
            sync: false,
        },
    ) {
        let _ = crate::fs::vfs::write(fd, content.as_bytes());
        let _ = crate::fs::vfs::close(fd);
    }
}

/// Write the current group database to `/System/users/group`.
fn persist_group() {
    let groups = GROUPS.lock();
    let mut content = alloc::string::String::new();
    for group in groups.iter() {
        if !group.used {
            continue;
        }
        content.push_str(group.name_str());
        content.push(':');
        let mut gid_buf = [0u8; 8];
        let gid_str = format_u16(group.gid, &mut gid_buf);
        content.push_str(gid_str);
        content.push(':');
        for i in 0..group.member_count as usize {
            if i > 0 {
                content.push(',');
            }
            let mlen = group.members[i].iter().position(|&b| b == 0).unwrap_or(32);
            if let Ok(mstr) = core::str::from_utf8(&group.members[i][..mlen]) {
                content.push_str(mstr);
            }
        }
        content.push('\n');
    }
    drop(groups);

    if let Ok(fd) = crate::fs::vfs::open(
        "/System/users/group",
        crate::fs::file::FileFlags {
            read: false,
            write: true,
            append: false,
            create: true,
            truncate: true,
            sync: false,
        },
    ) {
        let _ = crate::fs::vfs::write(fd, content.as_bytes());
        let _ = crate::fs::vfs::close(fd);
    }
}

fn format_u16(val: u16, buf: &mut [u8; 8]) -> &str {
    if val == 0 {
        return "0";
    }
    let mut n = val;
    let mut i = 7;
    while n > 0 {
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if i == 0 {
            break;
        }
        i -= 1;
    }
    core::str::from_utf8(&buf[i + 1..8]).unwrap_or("0")
}
