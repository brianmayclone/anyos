//! Per-user, per-app runtime permission storage.
//!
//! Permission files are stored at `/System/users/perm/{uid}/{app_id}` and contain
//! the granted capabilities and those the user was asked about. The kernel creates directories as needed.

use crate::fs::file::FileFlags;
use crate::fs::vfs;
use crate::task::capabilities::{CapSet, Decision};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// Build the filesystem path for a given uid and app_id.
fn perm_path(uid: u16, app_id: &str) -> String {
    format!("/System/users/perm/{}/{}", uid, super::app_id::known(app_id))
}

/// Ensure the directory `/System/users/perm/{uid}/` exists, creating
/// intermediate directories as needed.
///
/// Each level is created explicitly and errors are swallowed only for
/// AlreadyExists — a missing parent (e.g. a read-only / not-yet-mounted
/// `/System`) is logged so the downstream `write_stored_perms` NotFound
/// failure has an obvious breadcrumb instead of failing silently.
fn ensure_perm_dir(uid: u16) {
    for dir in ["/System/users", "/System/users/perm"] {
        match vfs::mkdir(dir) {
            Ok(_) => {}
            Err(crate::fs::vfs::FsError::AlreadyExists) => {}
            Err(e) => {
                crate::serial_println!("PERM: ensure_perm_dir: mkdir('{}') failed: {:?}", dir, e);
            }
        }
    }
    let dir = format!("/System/users/perm/{}", uid);
    match vfs::mkdir(&dir) {
        Ok(_) => {}
        Err(crate::fs::vfs::FsError::AlreadyExists) => {}
        Err(e) => {
            crate::serial_println!("PERM: ensure_perm_dir: mkdir('{}') failed: {:?}", dir, e);
        }
    }
}

/// Whether a bundle lies in a folder of the system. Bundles elsewhere, such as
/// in a home folder, get no rights merely by declaring them.
pub fn system_bundle(path: &str) -> bool {
    let path = vfs::path::normalize_path(path);
    path.starts_with("/Applications/") || path.starts_with("/System/")
}

/// Read the user's decision for (uid, app_id). `None` if there is none.
pub fn read_decision(uid: u16, app_id: &str) -> Option<Decision> {
    let _internal = vfs::enter::Internal::begin();
    let data = vfs::read_file_to_vec(&perm_path(uid, app_id)).ok()?;
    parse_decision(core::str::from_utf8(&data).ok()?)
}

pub(crate) fn parse_decision(text: &str) -> Option<Decision> {
    let value = |key: &str| {
        let rest = text.lines().find_map(|l| l.trim().strip_prefix(key))?;
        match rest.strip_prefix("0x") {
            Some(hex) => u32::from_str_radix(hex, 16).ok(),
            None => rest.parse().ok(),
        }
    };
    Some(Decision { granted: value("granted=")?, asked: value("asked=") })
}

/// Read stored granted capabilities for (uid, app_id).
pub fn read_stored_perms(uid: u16, app_id: &str) -> Option<CapSet> {
    read_decision(uid, app_id).map(|d| d.granted)
}

/// Write granted capabilities for (uid, app_id). Creates directories as needed.
/// `asked` is added to what the user was asked about before. 0 changes only
/// the grant, as the switches in Settings do.
/// Returns `true` on success.
pub fn write_stored_perms(uid: u16, app_id: &str, granted: CapSet, asked: CapSet) -> bool {
    write_labelled(uid, app_id, granted, asked, "")
}

fn write_labelled(uid: u16, app_id: &str, granted: CapSet, asked: CapSet, label: &str) -> bool {
    let _internal = vfs::enter::Internal::begin();
    let before = read_decision(uid, app_id).and_then(|d| d.asked);
    ensure_perm_dir(uid);
    let path = perm_path(uid, app_id);
    let mut content = format!("granted=0x{:x}\n", granted);
    if asked != 0 || before.is_some() {
        content += &format!("asked=0x{:x}\n", asked | before.unwrap_or(0));
    }
    if !label.is_empty() {
        content += &format!("label={label}\n");
    }
    let flags = FileFlags {
        read: true,
        write: true,
        append: false,
        create: true,
        truncate: true,
        sync: false,
    };
    match vfs::open(&path, flags) {
        Ok(fd) => {
            let wrote = vfs::write(fd, content.as_bytes());
            let closed = vfs::close(fd);
            match (wrote, closed) {
                (Ok(n), Ok(())) if n == content.len() => true,
                // Short write or close error — surface as a warning so a
                // half-written permission file doesn't silently cause sys_spawn
                // to loop back into the permdialog forever.
                (Ok(n), Ok(())) => {
                    crate::serial_println!(
                        "PERM: short write path='{}' wrote={} expected={}",
                        path,
                        n,
                        content.len()
                    );
                    false
                }
                (Err(e), _) => {
                    crate::serial_println!("PERM: write failed path='{}' err={:?}", path, e);
                    false
                }
                (Ok(_), Err(e)) => {
                    crate::serial_println!("PERM: close failed path='{}' err={:?}", path, e);
                    false
                }
            }
        }
        Err(e) => {
            crate::serial_println!("PERM: open failed path='{}' err={:?}", path, e);
            false
        }
    }
}

/// The user lets this program start commands of anyOS from now on.
/// `label` is one line that tells it from others with the same name.
pub(crate) fn allow_commands(uid: u16, app_id: &str, label: &str) -> bool {
    let granted = read_stored_perms(uid, app_id).unwrap_or(0);
    let asked = super::commands::CAP_COMMANDS;
    // The same program before an update
    for (old, caps, name) in list_apps_with_perms(uid) {
        if name == label && old != app_id && caps == asked {
            delete_stored_perms(uid, &old);
        }
    }
    write_labelled(uid, app_id, granted | asked, asked, label)
}

/// Delete stored permissions for (uid, app_id). Returns `true` if the file was deleted.
pub fn delete_stored_perms(uid: u16, app_id: &str) -> bool {
    let _internal = vfs::enter::Internal::begin();
    let path = perm_path(uid, app_id);
    vfs::delete(&path).is_ok()
}

/// List all app IDs with stored permissions for a given uid.
/// Returns a vector of `(app_id, granted_caps, label)`. Most have no label.
pub fn list_apps_with_perms(uid: u16) -> Vec<(String, CapSet, String)> {
    let _internal = vfs::enter::Internal::begin();
    let dir = format!("/System/users/perm/{}", uid);
    let entries = match vfs::read_dir(&dir) {
        Ok(e) => e,
        Err(_) => return Vec::new(),
    };

    let mut result = Vec::new();
    for entry in &entries {
        if entry.file_type == crate::fs::file::FileType::Regular {
            let app_id = &entry.name;
            let Ok(data) = vfs::read_file_to_vec(&perm_path(uid, app_id)) else { continue };
            let text = core::str::from_utf8(&data).unwrap_or("");
            if let Some(decision) = parse_decision(text) {
                let label = text.lines().find_map(|line| line.strip_prefix("label=")).unwrap_or("");
                result.push((app_id.clone(), decision.granted, label.into()));
            }
        }
    }
    result
}
