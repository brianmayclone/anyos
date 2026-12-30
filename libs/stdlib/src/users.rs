//! User and group management syscall wrappers.

use crate::raw::*;

/// Add a new user. Root only.
/// Returns 0 on success, u32::MAX on error.
pub fn adduser(username: &str, password: &str, fullname: &str, homedir: &str) -> u32 {
    let mut ubuf = [0u8; 33];
    let ulen = username.len().min(32);
    ubuf[..ulen].copy_from_slice(&username.as_bytes()[..ulen]);
    ubuf[ulen] = 0;

    let mut pbuf = [0u8; 65];
    let plen = password.len().min(64);
    pbuf[..plen].copy_from_slice(&password.as_bytes()[..plen]);
    pbuf[plen] = 0;

    let mut fbuf = [0u8; 65];
    let flen = fullname.len().min(64);
    fbuf[..flen].copy_from_slice(&fullname.as_bytes()[..flen]);
    fbuf[flen] = 0;

    let mut hbuf = [0u8; 65];
    let hlen = homedir.len().min(64);
    hbuf[..hlen].copy_from_slice(&homedir.as_bytes()[..hlen]);
    hbuf[hlen] = 0;

    // Pack 4 pointers into a struct the kernel expects
    let ptrs: [u64; 4] = [
        ubuf.as_ptr() as u64,
        pbuf.as_ptr() as u64,
        fbuf.as_ptr() as u64,
        hbuf.as_ptr() as u64,
    ];
    syscall1(SYS_ADDUSER, ptrs.as_ptr() as u64)
}

/// Result of `chpasswd`: nothing changed, the old password still counts.
pub const NOT_SAVED: u32 = u32::MAX - 1;

/// Change a user's password.
/// Root can change any user's password (old_password ignored).
/// Non-root must provide correct old_password and can only change own password.
/// Returns 0 on success, `NOT_SAVED` if the old password was right but the new
/// one could not be stored, `u32::MAX` if the change was refused.
pub fn chpasswd(username: &str, old_password: &str, new_password: &str) -> u32 {
    let mut ubuf = [0u8; 33];
    let ulen = username.len().min(32);
    ubuf[..ulen].copy_from_slice(&username.as_bytes()[..ulen]);
    ubuf[ulen] = 0;

    let mut obuf = [0u8; 65];
    let olen = old_password.len().min(64);
    obuf[..olen].copy_from_slice(&old_password.as_bytes()[..olen]);
    obuf[olen] = 0;

    let mut nbuf = [0u8; 65];
    let nlen = new_password.len().min(64);
    nbuf[..nlen].copy_from_slice(&new_password.as_bytes()[..nlen]);
    nbuf[nlen] = 0;

    let ptrs: [u64; 3] = [
        ubuf.as_ptr() as u64,
        obuf.as_ptr() as u64,
        nbuf.as_ptr() as u64,
    ];
    syscall1(SYS_CHPASSWD, ptrs.as_ptr() as u64)
}

/// Delete a user by UID. Root only.
pub fn deluser(uid: u16) -> u32 {
    syscall1(SYS_DELUSER, uid as u64)
}

/// List all users. Writes "uid:username\n..." to buf.
/// Returns bytes written.
pub fn listusers(buf: &mut [u8]) -> u32 {
    syscall2(SYS_LISTUSERS, buf.as_mut_ptr() as u64, buf.len() as u64)
}

/// Add a new group. Root only.
/// Returns 0 on success.
pub fn addgroup(name: &str, gid: u16) -> u32 {
    let mut nbuf = [0u8; 33];
    let nlen = name.len().min(32);
    nbuf[..nlen].copy_from_slice(&name.as_bytes()[..nlen]);
    nbuf[nlen] = 0;

    // Pack name_ptr + gid
    let ptrs: [u64; 2] = [nbuf.as_ptr() as u64, gid as u64];
    syscall1(SYS_ADDGROUP, ptrs.as_ptr() as u64)
}

/// Delete a group by GID. Root only.
pub fn delgroup(gid: u16) -> u32 {
    syscall1(SYS_DELGROUP, gid as u64)
}

/// List all groups. Writes "gid:groupname\n..." to buf.
/// Returns bytes written.
pub fn listgroups(buf: &mut [u8]) -> u32 {
    syscall2(SYS_LISTGROUPS, buf.as_mut_ptr() as u64, buf.len() as u64)
}

/// Enroll (uid 0) or update a directory user. Returns assigned UID or u32::MAX.
/// Root only. The profile includes the UPN and must not contain credentials.
pub fn configure_directory(uid: u16, domain: &str, profile: &str) -> u32 {
    if domain.is_empty() || domain.len() > 15 || profile.is_empty() || profile.len() > 4096 {
        return u32::MAX;
    }
    syscall5(SYS_CONFIGURE_DIRECTORY, uid as u64, domain.as_ptr() as u64,
             domain.len() as u64, profile.as_ptr() as u64, profile.len() as u64)
}

/// Retain the identity and home but block subsequent sign-ins. Root only.
pub fn disable_directory(uid: u16) -> u32 {
    syscall5(SYS_CONFIGURE_DIRECTORY, uid as u64, 0, 0, 0, 0)
}

/// Read the verified profile of a disabled account for administrator reactivation.
pub fn disabled_directory_profile(uid: u16, buf: &mut [u8]) -> Option<&str> {
    let n = syscall5(SYS_CONFIGURE_DIRECTORY, uid as u64, 0, 0, buf.as_mut_ptr() as u64, buf.len() as u64);
    core::str::from_utf8(buf.get(..n as usize)?).ok()
}

/// NetBIOS domain for an active or disabled directory user. Root only.
pub fn directory_domain(uid: u16, buf: &mut [u8]) -> Option<&str> {
    let n = syscall5(SYS_CONFIGURE_DIRECTORY, uid as u64, 0, 1, buf.as_mut_ptr() as u64, buf.len() as u64);
    core::str::from_utf8(buf.get(..n as usize)?).ok()
}

/// Replace supported interactive rights on matching active AD accounts as
/// one database update. Returns changed count or u32::MAX. Root only.
pub fn sync_directory_rights(dns: &str, domain: &str, dc: &str, pin: &str, rights: &str) -> u32 {
    if [dns, domain, dc, pin, rights].iter().any(|v| v.is_empty() || v.len() > 4096 || v.contains('\0')) {
        return u32::MAX;
    }
    let request = [dns, domain, dc, pin, rights].join("\0");
    syscall5(SYS_CONFIGURE_DIRECTORY, 0, 0, 2, request.as_ptr() as u64, request.len() as u64)
}

fn first_account_state() -> u32 {
    let state = syscall2(SYS_FIRST_ACCOUNT, 0, 0);
    if state == u32::MAX { 0 } else { state }
}

/// Whether the guided start has to make the first account. Root only.
pub fn first_account_needed() -> bool {
    first_account_state() & 1 != 0
}

/// Whether somebody else than root can sign in and manage this computer. Root only.
pub fn administrator_exists() -> bool {
    first_account_state() & 2 != 0
}

/// Whether the user of this program may agree to changes of the computer
pub fn is_administrator() -> bool {
    first_account_state() & 4 != 0
}

/// Make the first account of a new installation, an administrator. Root only,
/// and only while there is none. Returns its number.
pub fn create_first(username: &str, password: &str, fullname: &str) -> Option<u16> {
    if [username, password, fullname].iter().any(|v| v.contains('\0')) || password.len() > 64 {
        return None;
    }
    let mut request = [username, password, fullname].join("\0").into_bytes();
    let uid = syscall2(SYS_FIRST_ACCOUNT, request.as_ptr() as u64, request.len() as u64);
    for byte in &mut request {
        unsafe { core::ptr::write_volatile(byte, 0) };
    }
    u16::try_from(uid).ok()
}

/// Asks for a password in the terminal of this program and shows a `*` for
/// each character. `None` if the input ends or Ctrl+C is pressed.
pub fn read_password(prompt: &str) -> Option<crate::String> {
    let show = |text: &str| {
        crate::fs::write(1, text.as_bytes());
    };
    show(prompt);
    // Without a terminal, the input comes from another program.
    let terminal = crate::ipc::terminal_keys(true).is_some();
    let mut line = crate::Vec::new();
    let mut escape = false;
    let done = loop {
        let mut key = [0u8; 1];
        match crate::fs::read(0, &mut key) {
            1 => {}
            0 if !terminal => {
                crate::process::sleep(10);
                continue;
            }
            _ => break false,
        }
        match key[0] {
            // Cursor keys and the like: ESC [ ... letter
            0x1b => escape = true,
            b'[' | b'O' | b'0'..=b'9' | b';' if escape => {}
            _ if escape => escape = false,
            b'\r' | b'\n' => break true,
            3 | 4 => break false,
            8 | 127 => {
                let empty = line.is_empty();
                while line.pop().is_some_and(|byte: u8| byte & 0xc0 == 0x80) {}
                if terminal && !empty {
                    show("\x08 \x08");
                }
            }
            byte if byte >= b' ' => {
                line.push(byte);
                if terminal && byte & 0xc0 != 0x80 {
                    show("*");
                }
            }
            _ => {}
        }
    };
    if terminal {
        crate::ipc::terminal_keys(false);
        show("\n");
    }
    let text = crate::String::from_utf8(line);
    done.then_some(text.ok()?)
}
