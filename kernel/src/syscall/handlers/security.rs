//! User identity, management, and permission syscall handlers.
//!
//! Covers user/group CRUD, authentication, file ownership (chmod/chown),
//! capability queries, and application permission management.

use super::helpers::{
    copy_to_user_bytes, copy_user_bytes, fs_err, read_user_str_safe, resolve_name,
};

/// SYS_GET_CAPABILITIES: Return the calling thread's capability bitmask.
pub fn sys_get_capabilities() -> u32 {
    crate::task::scheduler::current_thread_capabilities()
}

// =========================================================================
// User identity & management
// =========================================================================

/// SYS_GETUID: Return the calling thread's user ID.
pub fn sys_getuid() -> u32 {
    crate::task::scheduler::current_thread_uid() as u32
}

/// SYS_GETGID: Return the calling thread's group ID.
pub fn sys_getgid() -> u32 {
    crate::task::scheduler::current_thread_gid() as u32
}

/// The sign-in screen, and the guided start that makes the first account
#[cfg(target_arch = "x86_64")]
fn at_screen(image: u32) -> bool {
    use crate::fs::vfs::protected::{LOGIN, SETTINGS};
    // Of the pages of Settings only this one signs somebody in.
    image == LOGIN || image == SETTINGS
}

/// After a sign-in: tells the graphics driver if it was at the screen.
fn signed_in_at_screen() {
    #[cfg(target_arch = "x86_64")]
    if at_screen(crate::task::scheduler::current_system_image()) {
        crate::drivers::module::graphics_trial::signed_in();
    }
}

/// SYS_AUTHENTICATE: Verify credentials and set uid/gid on the calling process.
/// arg1 = username_ptr (null-terminated), arg2 = password_ptr (null-terminated).
/// Returns 0 on success, u32::MAX on failure.
pub fn sys_authenticate(username_ptr: u64, password_ptr: u64) -> u32 {
    if crate::task::users::windows_setup::is_current() || crate::task::scheduler::current_is_command() {
        return u32::MAX;
    }
    let username = match read_user_str_safe(username_ptr) {
        Some(s) => s,
        None => return u32::MAX,
    };
    let password = match read_user_str_safe(password_ptr) {
        Some(s) => s,
        None => return u32::MAX,
    };

    match crate::task::users::authenticate(username, password) {
        Some((uid, gid)) => {
            let tid = crate::task::scheduler::current_tid();
            crate::task::scheduler::set_process_identity(tid, uid, gid);
            #[cfg(target_arch = "x86_64")]
            crate::drivers::module::own::signed_in();
            signed_in_at_screen();
            crate::serial_verbose_println!(
                "  AUTH: T{} authenticated as {}(uid={}, gid={})",
                tid,
                username,
                uid,
                gid
            );
            0
        }
        None => {
            crate::serial_verbose_println!("  AUTH: Failed authentication for '{}'", username);
            u32::MAX
        }
    }
}

/// SYS_CHMOD: Change file permission mode.
/// arg1 = path_ptr, arg2 = new_mode (u16).
/// Only owner or root can change permissions.
pub fn sys_chmod(path_ptr: u64, mode: u32) -> u32 {
    let path = match read_user_str_safe(path_ptr) {
        Some(s) => s,
        None => return u32::MAX,
    };
    let resolved = match resolve_name(path) {
        Ok(path) => path,
        Err(e) => return e,
    };
    let mode = mode as u16;

    // Check ownership: must be owner or root
    let thread_uid = crate::task::scheduler::current_thread_uid();
    if thread_uid != 0 {
        if let Ok(perms) = crate::fs::vfs::get_permissions(&resolved) {
            if perms.0 != thread_uid && !crate::fs::vfs::maintains_entry(&resolved) {
                return u32::MAX; // Not owner and not root
            }
        }
    }

    match crate::fs::vfs::set_mode(&resolved, mode) {
        Ok(()) => 0,
        Err(e) => fs_err(e),
    }
}

/// SYS_SET_FILE_TIME: Set when a file was last changed and read. Owner or root.
/// arg1 = path_ptr, arg2 = seconds since 1970 (UTC), 0 = now.
/// A symbolic link at the end of the path is not followed.
pub fn sys_set_file_time(path_ptr: u64, seconds: u32) -> u32 {
    let Some(path) = read_user_str_safe(path_ptr) else { return u32::MAX };
    let resolved = match resolve_name(path) {
        Ok(path) => path,
        Err(e) => return e,
    };
    let stat = match crate::fs::vfs::lstat(&resolved) {
        Ok(stat) => stat,
        Err(e) => return fs_err(e),
    };
    let uid = crate::task::scheduler::current_thread_uid();
    if uid != 0 && uid != stat.uid && !crate::fs::vfs::maintains_entry(&resolved) {
        return u32::MAX;
    }
    let mtime = if seconds == 0 {
        let now = crate::time::wall_clock_unix_ns();
        ((now / 1_000_000_000) as u32, (now % 1_000_000_000) as u32)
    } else {
        (seconds, 0)
    };
    let change = crate::fs::timestamps::TimeUpdate { atime: Some(mtime.0), mtime: Some(mtime) };
    match crate::fs::vfs::set_times(&resolved, change, (stat.uid, stat.gid, stat.mode)) {
        Ok(_) => 0,
        Err(e) => fs_err(e),
    }
}

/// SYS_CHOWN: Change file owner/group. Root only, and LXE in its environment.
/// arg1 = path_ptr, arg2 = new_uid (u16), arg3 = new_gid (u16).
pub fn sys_chown(path_ptr: u64, uid: u32, gid: u32) -> u32 {
    let path = match read_user_str_safe(path_ptr) {
        Some(s) => s,
        None => return u32::MAX,
    };
    let resolved = match resolve_name(path) {
        Ok(path) => path,
        Err(e) => return e,
    };
    if !crate::task::scheduler::current_thread_is_root() && !crate::fs::vfs::maintains_entry(&resolved) {
        return u32::MAX;
    }

    match crate::fs::vfs::set_owner(&resolved, uid as u16, gid as u16) {
        Ok(()) => 0,
        Err(e) => fs_err(e),
    }
}

/// SYS_WXE_ADOPT: Give closed files of older Windows installations to the
/// account of approved ones. Root only.
/// arg1 = where to store [files changed, files with several names, folders not read] as u32,
/// 0 to ask how far the start of the system is with this and the services (anyone may),
/// 1 to say that it is finished,
/// 2 to ask whether Windows code takes the caller for an administrator,
/// 3 to say that the calling thread begins with it
pub fn sys_wxe_adopt(out: u64) -> u32 {
    use crate::fs::vfs::windows_shared;
    use crate::task::users::windows_setup;
    if out == 0 {
        return windows_shared::prepared();
    }
    if out == 2 {
        return u32::from(windows_setup::installer(crate::task::scheduler::current_thread_uid()));
    }
    if out == 1 || out == 3 {
        if !crate::task::scheduler::current_thread_is_root() {
            return u32::MAX;
        }
        if out == 3 {
            windows_shared::begin_preparing(crate::task::scheduler::current_tid());
        } else {
            windows_shared::finish_preparing();
        }
        return 0;
    }
    if !crate::task::scheduler::current_thread_is_root() || !windows_setup::available() {
        return u32::MAX;
    }
    match windows_shared::adopt() {
        Ok(counts) => {
            let mut bytes = [0u8; 12];
            for (to, n) in bytes.chunks_exact_mut(4).zip(counts) {
                to.copy_from_slice(&n.to_le_bytes());
            }
            if copy_to_user_bytes(out, &bytes, bytes.len()) { 0 } else { u32::MAX }
        }
        Err(e) => fs_err(e),
    }
}

/// SYS_ADDUSER: Add a user. Root only.
/// arg1 = ptr to packed struct: [username_ptr: u64, password_ptr: u64, fullname_ptr: u64, homedir_ptr: u64]
pub fn sys_adduser(data_ptr: u64) -> u32 {
    // Root-only check
    if !crate::task::scheduler::current_thread_is_root() {
        return u32::MAX;
    }
    // Stdlib packs 4 pointers as [u64; 4] (x86_64 pointer size)
    let raw = match copy_user_bytes(data_ptr, 32, 32) {
        Some(v) => v,
        None => return u32::MAX,
    };
    let ptrs = [
        u64::from_le_bytes(raw[0..8].try_into().unwrap()),
        u64::from_le_bytes(raw[8..16].try_into().unwrap()),
        u64::from_le_bytes(raw[16..24].try_into().unwrap()),
        u64::from_le_bytes(raw[24..32].try_into().unwrap()),
    ];
    let username = match read_user_str_safe(ptrs[0] as u64) {
        Some(s) => s,
        None => return u32::MAX,
    };
    let password = match read_user_str_safe(ptrs[1] as u64) {
        Some(s) => s,
        None => return u32::MAX,
    };
    let fullname = match read_user_str_safe(ptrs[2] as u64) {
        Some(s) if !s.is_empty() => s,
        _ => username,
    };
    let homedir_default = alloc::format!("/Users/{}", username);
    let homedir = match read_user_str_safe(ptrs[3] as u64) {
        Some(s) if !s.is_empty() => s,
        _ => &homedir_default,
    };

    use crate::task::users::first::names;
    let plain = |text: &str| !text.contains(':') && !text.chars().any(char::is_control);
    if !names::valid(username) || names::reserved(username) || !plain(fullname) || !plain(homedir) {
        return u32::MAX;
    }

    let uid = crate::task::users::next_uid();
    if uid == 0 {
        return u32::MAX;
    }
    let gid = uid; // Default: same as uid

    if !crate::syscall::windows::hives::renew(uid) {
        return u32::MAX;
    }
    if crate::task::users::add_user(username, password, uid, gid, fullname, homedir) {
        // Create home directory
        let _ = crate::fs::vfs::mkdir(homedir);
        let docs = alloc::format!("{}/Documents", homedir);
        let _ = crate::fs::vfs::mkdir(&docs);

        // Set ownership on home directory
        let _ = crate::fs::vfs::set_owner(&docs, uid, gid);
        let _ = crate::fs::vfs::set_owner(homedir, uid, gid);
        let _ = crate::fs::vfs::set_mode(homedir, 0xFF0); // owner+group full, others none

        crate::serial_verbose_println!(
            "  ADDUSER: Created user '{}' uid={} gid={} home={}",
            username,
            uid,
            gid,
            homedir
        );
        uid as u32
    } else {
        u32::MAX
    }
}

/// SYS_DELUSER: Remove a user by UID. Root only.
pub fn sys_deluser(uid: u32) -> u32 {
    if !crate::task::scheduler::current_thread_is_root() {
        return u32::MAX;
    }
    if crate::task::users::remove_user(uid as u16) {
        0
    } else {
        u32::MAX
    }
}

/// SYS_CHPASSWD: Change a user's password.
/// data_ptr -> [username_ptr: u64, old_password_ptr: u64, new_password_ptr: u64]
/// Root can change any password (old_password ignored).
/// Non-root must provide correct old_password and can only change own password.
/// Returns 0 on success, u32::MAX on failure.
pub fn sys_chpasswd(data_ptr: u64) -> u32 {
    let raw = match copy_user_bytes(data_ptr, 24, 24) {
        Some(v) => v,
        None => return u32::MAX,
    };
    let ptrs = [
        u64::from_le_bytes(raw[0..8].try_into().unwrap()),
        u64::from_le_bytes(raw[8..16].try_into().unwrap()),
        u64::from_le_bytes(raw[16..24].try_into().unwrap()),
    ];
    let username = match read_user_str_safe(ptrs[0] as u64) {
        Some(s) => s,
        None => return u32::MAX,
    };
    let old_password = match read_user_str_safe(ptrs[1] as u64) {
        Some(s) => s,
        None => return u32::MAX,
    };
    let new_password = match read_user_str_safe(ptrs[2] as u64) {
        Some(s) => s,
        None => return u32::MAX,
    };

    if crate::task::users::windows_setup::is_current() {
        return u32::MAX;
    }
    let caller_uid = crate::task::scheduler::current_thread_uid();
    let is_root = caller_uid == 0;

    if !is_root {
        // Non-root: verify the target is the caller's own account
        let target = match crate::task::users::lookup_username(username) {
            Some(u) => u,
            None => return u32::MAX,
        };
        if target.uid != caller_uid {
            return u32::MAX; // can only change own password
        }
        // Verify old password
        if crate::task::users::authenticate(username, old_password).is_none() {
            return u32::MAX;
        }
    }

    if crate::task::users::change_password(username, new_password) {
        crate::serial_verbose_println!("  CHPASSWD: Password changed for '{}'", username);
        0
    } else {
        u32::MAX
    }
}

/// SYS_LISTUSERS: List all users into a buffer.
/// arg1 = buf_ptr, arg2 = buf_len. Returns bytes written.
pub fn sys_listusers(buf_ptr: u64, buf_len: u32) -> u32 {
    if buf_ptr == 0 || buf_len == 0 {
        return 0;
    }
    let cap = (buf_len as usize).min(64 * 1024);
    let mut kbuf = alloc::vec![0u8; cap];
    let n = crate::task::users::list_users(&mut kbuf);
    if n == 0 {
        return 0;
    }
    if copy_to_user_bytes(buf_ptr, &kbuf[..n], cap) {
        n as u32
    } else {
        0
    }
}

/// SYS_ADDGROUP: Add a group. Root only.
/// arg1 = ptr to packed struct: [name_ptr: u64, gid: u32]
pub fn sys_addgroup(data_ptr: u64) -> u32 {
    if !crate::task::scheduler::current_thread_is_root() {
        return u32::MAX;
    }
    // Stdlib packs [name_ptr: u64, gid: u64]
    let raw = match copy_user_bytes(data_ptr, 16, 16) {
        Some(v) => v,
        None => return u32::MAX,
    };
    let name_ptr = u64::from_le_bytes(raw[0..8].try_into().unwrap());
    let gid = u64::from_le_bytes(raw[8..16].try_into().unwrap()) as u16;
    let name = match read_user_str_safe(name_ptr) {
        Some(s) => s,
        None => return u32::MAX,
    };
    if crate::task::users::add_group(name, gid) {
        0
    } else {
        u32::MAX
    }
}

/// SYS_DELGROUP: Remove a group by GID. Root only.
pub fn sys_delgroup(gid: u32) -> u32 {
    if !crate::task::scheduler::current_thread_is_root() {
        return u32::MAX;
    }
    if crate::task::users::remove_group(gid as u16) {
        0
    } else {
        u32::MAX
    }
}

/// SYS_LISTGROUPS: List all groups into a buffer.
pub fn sys_listgroups(buf_ptr: u64, buf_len: u32) -> u32 {
    if buf_ptr == 0 || buf_len == 0 {
        return 0;
    }
    let cap = (buf_len as usize).min(64 * 1024);
    let mut kbuf = alloc::vec![0u8; cap];
    let n = crate::task::users::list_groups(&mut kbuf);
    if n == 0 {
        return 0;
    }
    if copy_to_user_bytes(buf_ptr, &kbuf[..n], cap) {
        n as u32
    } else {
        0
    }
}

/// SYS_GETUSERNAME: Get username for a UID.
/// arg1 = uid, arg2 = buf_ptr, arg3 = buf_len. Returns bytes written.
pub fn sys_getusername(uid: u32, buf_ptr: u64, buf_len: u32) -> u32 {
    if buf_ptr == 0 || buf_len == 0 {
        return 0;
    }
    let cap = (buf_len as usize).min(256);
    let mut kbuf = [0u8; 256];
    let n = crate::task::users::get_username(uid as u16, &mut kbuf[..cap]);
    if n == 0 {
        return 0;
    }
    if copy_to_user_bytes(buf_ptr, &kbuf[..n], cap) {
        n as u32
    } else {
        0
    }
}

/// Return the configured absolute home directory. Never return a truncated
/// path, which could send a desktop file operation to the wrong directory.
pub fn sys_gethomedir(uid: u32, buf_ptr: u64, buf_len: u32) -> u32 {
    let Ok(uid) = u16::try_from(uid) else {
        return u32::MAX;
    };
    let Some(user) = crate::task::users::lookup_uid(uid) else {
        return u32::MAX;
    };
    let path = user.homedir_str();
    if buf_ptr == 0 || !path.starts_with('/') || path.len() > buf_len as usize {
        return u32::MAX;
    }
    if copy_to_user_bytes(buf_ptr, path.as_bytes(), path.len()) {
        path.len() as u32
    } else {
        u32::MAX
    }
}

/// SYS_SET_IDENTITY: Root-only. Set uid/gid on calling process.
/// arg1 = uid. The kernel looks up the user's gid from the user database.
/// Sets uid/gid on ALL threads sharing the caller's page_directory.
/// Returns 0 on success, u32::MAX on failure.
pub fn sys_set_identity(uid: u32) -> u32 {
    // Only root can call this
    if !crate::task::scheduler::current_thread_is_root() {
        return u32::MAX;
    }

    let uid16 = uid as u16;
    if uid16 == crate::task::users::driver_visit::UID && crate::task::users::driver_visit::available() {
        return u32::MAX;
    }
    if uid16 == crate::task::users::linux_admin::UID && crate::task::users::linux_admin::available() {
        return u32::MAX;
    }
    // Only the kernel starts programs with this account.
    if [crate::task::users::windows_setup::UID, crate::task::users::windows_setup::NOBODY].contains(&uid16)
        && crate::task::users::windows_setup::available() {
        return u32::MAX;
    }

    // Look up gid from user database
    let gid = crate::task::users::lookup_gid_for_uid(uid16);

    // Get current thread's TID to find all threads in this process
    let tid = crate::task::scheduler::current_tid();
    crate::task::scheduler::set_process_identity(tid, uid16, gid);
    // The login has checked the account of a directory itself.
    signed_in_at_screen();
    0
}

/// The calling process and all it starts lose the rights of an administrator
/// for good. As root it then only reads files that belong to root or that
/// everybody may read. Returns 0 on success.
pub fn sys_give_up_administrator() -> u32 {
    use crate::task::{restriction::{Restriction, ADMINISTRATORS, FULL}, scheduler};
    let Some(space) = scheduler::current_thread_page_directory() else {
        return u32::MAX;
    };
    scheduler::restrict_process(space.as_u64(), Restriction::new(ADMINISTRATORS, None, FULL));
    0
}

// =========================================================================
// App permission syscalls
// =========================================================================

/// SYS_PERM_CHECK (250): Check stored permissions for an app.
/// arg1 = app_id_ptr (null-terminated string), arg2 = uid (0 = use caller's uid).
/// Returns the granted capability bitmask, or u32::MAX if no permission file exists.
pub fn sys_perm_check(app_id_ptr: u64, uid_arg: u32) -> u32 {
    let app_id = match read_user_str_safe(app_id_ptr) {
        Some(s) => s,
        None => return u32::MAX,
    };
    let uid = if uid_arg == 0 {
        crate::task::scheduler::current_thread_uid()
    } else {
        uid_arg as u16
    };

    match crate::task::permissions::read_stored_perms(uid, app_id) {
        Some(granted) => granted,
        None => u32::MAX,
    }
}

/// SYS_PERM_STORE (251): Store granted permissions for an app.
/// arg1 = app_id_ptr, arg2 = granted bitmask, in the upper half what the user was asked about, arg3 = uid (0 = caller's uid).
/// Returns 0 on success, u32::MAX on failure.
pub fn sys_perm_store(app_id_ptr: u64, decision: u64, uid_arg: u32) -> u32 {
    let (granted, asked) = (decision as u32, (decision >> 32) as u32);
    let app_id = match read_user_str_safe(app_id_ptr) {
        Some(s) => s,
        None => return u32::MAX,
    };
    let uid = if uid_arg == 0 {
        crate::task::scheduler::current_thread_uid()
    } else {
        uid_arg as u16
    };

    if crate::task::permissions::write_stored_perms(uid, app_id, granted, asked) {
        crate::serial_verbose_println!(
            "PERM_STORE: uid={} app='{}' granted={:#x}",
            uid,
            app_id,
            granted
        );
        0
    } else {
        u32::MAX
    }
}

/// SYS_PERM_LIST (252): List all apps with stored permissions for the caller's uid.
/// arg1 = buf_ptr, arg2 = buf_size.
/// Writes entries as "app_id\x1Fgranted_hex\n" packed into the buffer.
/// Returns number of entries written.
pub fn sys_perm_list(buf_ptr: u64, buf_size: u32) -> u32 {
    let uid = crate::task::scheduler::current_thread_uid();
    let apps = crate::task::permissions::list_apps_with_perms(uid);

    if buf_ptr == 0 || buf_size == 0 {
        return apps.len() as u32;
    }

    let cap = (buf_size as usize).min(64 * 1024);
    let mut out = alloc::vec::Vec::with_capacity(cap);
    let mut count = 0u32;

    for (app_id, granted, label) in &apps {
        // Format: "app_id\x1Fgranted_hex\n", with "\x1Flabel" before the end if there is one
        let mark = if label.is_empty() { "" } else { "\x1F" };
        let entry = alloc::format!("{}\x1F{:x}{}{}\n", app_id, granted, mark, label);
        let bytes = entry.as_bytes();
        if out.len() + bytes.len() > cap {
            break;
        }
        out.extend_from_slice(bytes);
        count += 1;
    }

    if !out.is_empty() && !copy_to_user_bytes(buf_ptr, &out, cap) {
        return 0;
    }

    count
}

/// SYS_PERM_DELETE (253): Delete stored permissions for an app.
/// arg1 = app_id_ptr. Uses caller's uid.
/// Returns 0 on success, u32::MAX on failure.
pub fn sys_perm_delete(app_id_ptr: u64) -> u32 {
    let app_id = match read_user_str_safe(app_id_ptr) {
        Some(s) => s,
        None => return u32::MAX,
    };
    let uid = crate::task::scheduler::current_thread_uid();

    if crate::task::permissions::delete_stored_perms(uid, app_id) {
        crate::serial_verbose_println!("PERM_DELETE: uid={} app='{}'", uid, app_id);
        0
    } else {
        u32::MAX
    }
}

/// SYS_PERM_PENDING_INFO (254): Read pending permission info from the calling thread.
/// arg1 = buf_ptr, arg2 = buf_size.
/// The pending info was stored by sys_spawn when it returned PERM_NEEDED.
/// Format: "app_id\x1Fapp_name\x1Fcaps_hex\x1Fbundle_path".
/// Returns bytes written (0 if no pending info).
pub fn sys_perm_pending_info(buf_ptr: u64, buf_size: u32) -> u32 {
    if buf_ptr == 0 || buf_size == 0 {
        return 0;
    }

    let mut kernel_buf = [0u8; 512];
    let len = crate::task::scheduler::current_perm_pending(&mut kernel_buf);
    if len == 0 {
        return 0;
    }

    let copy = len.min(buf_size as usize);
    if copy == 0 {
        return 0;
    }
    if copy_to_user_bytes(buf_ptr, &kernel_buf[..copy], 512) {
        copy as u32
    } else {
        0
    }
}

// =========================================================================
// Sessionhost registration
// =========================================================================

use core::sync::atomic::{AtomicU32, Ordering};

/// The TID of the registered Sessionhost process.
/// Only the Sessionhost may spawn `.app` bundles.
static SESSIONHOST_TID: AtomicU32 = AtomicU32::new(0);

/// SYS_REGISTER_SESSIONHOST (255): Register calling process as the session host.
/// The first caller wins until it exits: a logout ends the session host and
/// the next login starts a new one. Returns 0 on success, u32::MAX otherwise.
pub fn sys_register_sessionhost() -> u32 {
    let tid = crate::task::scheduler::current_tid();
    let previous = SESSIONHOST_TID.load(Ordering::SeqCst);
    if (previous == 0 || !crate::task::scheduler::thread_exists(previous))
        && SESSIONHOST_TID
            .compare_exchange(previous, tid, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    {
        crate::serial_verbose_println!("[OK] Sessionhost registered (TID={})", tid);
        0
    } else {
        u32::MAX
    }
}

/// The user who is signed in at the desktop.
pub fn sessionhost_uid() -> Option<u16> {
    match SESSIONHOST_TID.load(Ordering::SeqCst) {
        0 => None,
        tid => crate::task::scheduler::thread_app_identity(tid).map(|(_, uid, _, _)| uid),
    }
}

/// Check if the given TID is the registered Sessionhost (or a thread in the same process).
pub fn is_sessionhost(tid: u32) -> bool {
    let sh_tid = SESSIONHOST_TID.load(Ordering::SeqCst);
    if sh_tid == 0 {
        return false;
    }
    if tid == sh_tid {
        return true;
    }
    // Check if caller shares the same page directory (sibling thread)
    let sh_pd = crate::task::scheduler::thread_page_directory(sh_tid);
    let caller_pd = crate::task::scheduler::thread_page_directory(tid);
    sh_pd.is_some() && sh_pd == caller_pd
}

/// Only the trusted login process (still UID 0) needs directory configuration.
/// No password is passed through this syscall.
pub fn sys_directory_profile(uid: u32, ptr: u64, len: u32) -> u32 {
    // Users may see their own binding. The lock screen checks their password.
    let own = crate::task::scheduler::current_thread_uid();
    if (own != 0 && u32::from(own) != uid) || uid >= u16::MAX as u32 {
        return u32::MAX;
    }
    if ptr == 0 && len == 0 {
        return crate::task::users::lookup_uid(uid as u16)
            .map(|user| user.directory_domain().is_some() as u32)
            .unwrap_or(u32::MAX);
    }
    match crate::task::users::directory_profile(uid as u16) {
        Some(data) if data.len() <= len as usize && copy_to_user_bytes(ptr, &data, data.len()) => data.len() as u32,
        _ => u32::MAX,
    }
}

/// The guided start before the first sign-in. Without data: bit 0, an account
/// has to be made; bit 1, somebody else than root manages the computer. With
/// `name NUL password NUL full name`: make it and return its number.
/// Everybody else only learns bit 2: whether the caller is an administrator.
/// Only root asks, and only the guided start in Settings makes it.
pub fn sys_first_account(ptr: u64, size: u64) -> u32 {
    use crate::{fs::vfs::SETTINGS, task::{scheduler, users::first}};
    let (uid, gid) = scheduler::current_process_identity();
    let own = u32::from(super::authorization::administrator(uid, gid)) << 2;
    if !scheduler::current_thread_is_root() {
        return if size == 0 { own } else { u32::MAX };
    }
    if size == 0 {
        return u32::from(first::needed()) | u32::from(first::administrator_exists()) << 1 | own;
    }
    if scheduler::current_system_image() != SETTINGS {
        return u32::MAX;
    }
    let Some(mut bytes) = copy_user_bytes(ptr, size as usize, 256) else { return u32::MAX };
    let made = core::str::from_utf8(&bytes).ok().and_then(|text| {
        let mut parts = text.split('\0');
        let (name, password, full) = (parts.next()?, parts.next()?, parts.next()?);
        if parts.next().is_some() || password.len() > 64 { return None }
        first::create(name, password, full)
    });
    for byte in &mut bytes {
        unsafe { core::ptr::write_volatile(byte, 0) };
    }
    made.map_or(u32::MAX, u32::from)
}

/// Only the administrator can change login bindings or inspect disabled accounts.
pub fn sys_configure_directory(id: u64, domain_ptr: u64, len: u64, ptr: u64, size: u64) -> u32 {
    use crate::task::users;
    if !crate::task::scheduler::current_thread_is_root() || id >= u16::MAX as u64 {
        return u32::MAX;
    }
    let uid = id as u16;
    if domain_ptr == 0 {
        if id == 0 && len == 2 {
            return copy_user_bytes(ptr, size as usize, 4800)
                .and_then(|bytes| users::sync_rights(core::str::from_utf8(&bytes).ok()?))
                .unwrap_or(u32::MAX);
        }
        if ptr == 0 && size == 0 && len == 0 {
            return if users::disable(uid) { 0 } else { u32::MAX };
        }
        let bytes = match len {
            0 => users::disabled_profile(uid),
            1 => users::domain(uid).map(|name| name.into_bytes()),
            _ => None,
        };
        return match bytes {
            Some(data) if data.len() as u64 <= size && copy_to_user_bytes(ptr, &data, data.len()) => data.len() as u32,
            _ => u32::MAX,
        };
    }
    let Some(domain) = copy_user_bytes(domain_ptr, len as usize, 15) else { return u32::MAX };
    let Some(profile) = copy_user_bytes(ptr, size as usize, 4096) else { return u32::MAX };
    match (core::str::from_utf8(&domain), core::str::from_utf8(&profile)) {
        (Ok(domain), Ok(profile)) => users::configure(uid, domain, profile).map(u32::from).unwrap_or(u32::MAX),
        _ => u32::MAX,
    }
}
