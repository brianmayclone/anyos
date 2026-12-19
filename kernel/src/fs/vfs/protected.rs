//! Additional gates for machine-wide runtime maintenance. Existing DAC checks
//! remain in force. Classify the backing path after private mount translation.
use super::{vfs_lock, FileDescriptor, FsError};
use crate::syscall::handlers::authorization::{self, LINUX_RUNTIME, WINDOWS_RUNTIME};

const SYSTEM_PARENT: u32 = u32::MAX;

const IMAGES: [(&str, u32); 9] = [
    ("/Applications/Management/LXE Manager.app/LXE Manager", 1),
    ("/Applications/App Store.app/App Store", 2),
    ("/Applications/Terminal.app/Terminal", 3),
    ("/Applications/anyMail.app/anyMail", 7),
    ("/Applications/Calendar.app/Calendar", 8),
    ("/Applications/Contacts.app/Contacts", 9),
    ("/System/Accounts.app/Accounts", 10),
    ("/System/bin/keyringd", 11),
    ("/System/bin/spoold", 12),
];

/// Do not identify arbitrary bundles by their editable title, basename or ID.
pub(crate) fn system_image(path: &str) -> u32 {
    if !matches!(super::tmpfs::route(path), super::tmpfs::Route::Native) {
        return 0;
    }
    let caller = crate::task::scheduler::current_system_image();
    match path {
        "/System/bin/lxe" if caller == 2 => 2,
        "/System/bin/lxe" => 4,
        "/System/bin/wxe" => 5,
        "/System/bin/ai" => 6,
        _ => IMAGES
            .iter()
            .find(|(file, _)| *file == path)
            .map(|p| p.1)
            .unwrap_or(0),
    }
}

pub(super) fn scope(path: &str) -> Option<u32> {
    if path.split('/').any(|p| p == "..") {
        return classify(&super::path::normalize_path(path));
    }
    classify(path)
}

fn classify(path: &str) -> Option<u32> {
    let mut parts = path.split('/').filter(|s| !s.is_empty() && *s != ".");
    let system = parts.next()?;
    if system.eq_ignore_ascii_case("Applications") {
        let target = super::path::normalize_path(path);
        for (image, _) in IMAGES {
            if image.eq_ignore_ascii_case(&target)
                || (image.len() > target.len()
                    && image.as_bytes()[target.len()] == b'/'
                    && image.as_bytes()[..target.len()].eq_ignore_ascii_case(target.as_bytes()))
            {
                return Some(SYSTEM_PARENT);
            }
        }
        return None;
    }
    if !system.eq_ignore_ascii_case("System") {
        return None;
    }
    let Some(var) = parts.next() else {
        return Some(SYSTEM_PARENT);
    };
    if var.eq_ignore_ascii_case("axe") || var.eq_ignore_ascii_case("Accounts.app") { return Some(SYSTEM_PARENT); }
    if var.eq_ignore_ascii_case("etc") {
        // Changing the destination could redirect the next user's print job.
        return parts.next().is_none_or(|name| name.eq_ignore_ascii_case("printer.conf"))
            .then_some(SYSTEM_PARENT);
    }
    if var.eq_ignore_ascii_case("bin") {
        return match parts.next() {
            None => Some(SYSTEM_PARENT),
            Some(name) if name.eq_ignore_ascii_case("lxe") || name.eq_ignore_ascii_case("wxe")
                || name.eq_ignore_ascii_case("ai") || name.eq_ignore_ascii_case("keyringd")
                || name.eq_ignore_ascii_case("spoold")
                || name.as_bytes().last_chunk::<4>().is_some_and(|s| s.eq_ignore_ascii_case(b"mcpd")) => {
                Some(SYSTEM_PARENT)
            }
            _ => None,
        };
    }
    if !var.eq_ignore_ascii_case("var") {
        return None;
    }
    let Some(env) = parts.next() else {
        return Some(SYSTEM_PARENT);
    };
    if env.eq_ignore_ascii_case("lxe") {
        let Some(dir) = parts.next() else {
            return Some(LINUX_RUNTIME);
        };
        if dir.eq_ignore_ascii_case("db") {
            return Some(LINUX_RUNTIME);
        }
        if !dir.eq_ignore_ascii_case("rootfs") {
            return None;
        } // download staging
        let Some(top) = parts.next() else {
            return Some(LINUX_RUNTIME);
        };
        if top.eq_ignore_ascii_case("var") {
            match parts.next() {
                None => return Some(LINUX_RUNTIME),
                Some(name) if name.eq_ignore_ascii_case("lib") => {
                    if let Some(db) = parts.next() {
                        return ["dpkg", "apt"]
                            .iter()
                            .any(|d| d.eq_ignore_ascii_case(db))
                            .then_some(LINUX_RUNTIME);
                    }
                    return Some(LINUX_RUNTIME);
                }
                _ => return None,
            }
        }
        // Per-user files, volatile data and mount points are not system software.
        if [
            "tmp", "run", "dev", "sys", "proc", "home", "root", "mnt", "media",
        ]
        .iter()
        .any(|d| d.eq_ignore_ascii_case(top))
        {
            return None;
        }
        return Some(LINUX_RUNTIME);
    }
    if env.eq_ignore_ascii_case("wxe") {
        let Some(dir) = parts.next() else {
            return Some(WINDOWS_RUNTIME);
        };
        if dir.eq_ignore_ascii_case("db") {
            return Some(WINDOWS_RUNTIME);
        }
        if !dir.eq_ignore_ascii_case("drive_c") {
            return None;
        }
        let Some(top) = parts.next() else {
            return Some(WINDOWS_RUNTIME);
        };
        // System tasks can run shared Windows components at boot. Protect
        // their directories and parents against replacement by other users.
        if top.eq_ignore_ascii_case("Program Files") || top.eq_ignore_ascii_case("Program Files (x86)") {
            return match parts.next() {
                None => Some(WINDOWS_RUNTIME),
                Some(dir) if dir.eq_ignore_ascii_case("Common Files") => Some(WINDOWS_RUNTIME),
                _ => None,
            };
        }
        if !top.eq_ignore_ascii_case("Windows") {
            return None;
        }
        let Some(system) = parts.next() else {
            return Some(WINDOWS_RUNTIME);
        };
        return ["System32", "SysWOW64"]
            .iter()
            .any(|d| d.eq_ignore_ascii_case(system))
            .then_some(WINDOWS_RUNTIME);
    }
    None
}

// Cache builders are narrowly scoped to their own output and temporary
// siblings. Debian tools never receive the native package writer's authority.
fn cache_builder(path: &str) -> &'static [&'static str] {
    let Some(name) = path.strip_prefix("/System/var/lxe/rootfs/") else {
        return &[];
    };
    if name.split('/').any(|part| matches!(part, "." | ".." | "")) {
        return &[];
    }
    if matches!(name, "etc/ld.so.cache" | "etc/ld.so.cache~") {
        return &["/usr/sbin/ldconfig", "/sbin/ldconfig"];
    }
    let generated = |base: &str| {
        name == base
            || name
                .strip_prefix(base)
                .and_then(|s| s.strip_prefix('.'))
                .is_some_and(|s| s.len() == 6 && s.bytes().all(|c| c.is_ascii_alphanumeric()))
    };
    if generated("usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0/2.10.0/loaders.cache") {
        return &["/usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0/gdk-pixbuf-query-loaders"];
    }
    if generated("usr/share/glib-2.0/schemas/gschemas.compiled") {
        // Debian's /usr/bin entry can be a symlink. The LXE loader
        // records the resolved executable, never the caller's argv[0].
        return &[
            "/usr/bin/glib-compile-schemas",
            "/usr/lib/x86_64-linux-gnu/glib-2.0/glib-compile-schemas",
        ];
    }
    if let Some(rest) = name.strip_prefix("usr/share/mime/") {
        if !rest
            .split('/')
            .next()
            .unwrap_or("")
            .eq_ignore_ascii_case("packages")
        {
            return &["/usr/bin/update-mime-database"];
        }
    }
    &[]
}

fn enforce(action: Option<u32>, tools: &[&str]) -> Result<(), FsError> {
    if let Some(action) = action {
        if !authorization::allowed(action)
            && (tools.is_empty() || !authorization::cache_worker(tools))
        {
            return Err(FsError::PermissionDenied);
        }
    }
    Ok(())
}

pub(super) fn change(path: &str) -> Result<(), FsError> {
    enforce(scope(path), cache_builder(path))
}

pub(super) fn descriptor(slot: FileDescriptor) -> Result<(), FsError> {
    // Re-check at write time. An open description can survive a grant,
    // a rename or transfer to a different process.
    let (action, tools) = {
        let guard = vfs_lock();
        let file = guard
            .as_ref()
            .and_then(|fs| fs.open_files.get(slot as usize))
            .and_then(Option::as_ref)
            .ok_or(FsError::BadFd)?;
        (scope(&file.path), cache_builder(&file.path))
    };
    enforce(action, tools)
}

/// A writer must not keep an unprotected descriptor alias for a protected
/// destination. Require the caller to reopen through the canonical path.
pub(super) fn alias(source: &str, target: &str, leaf: &str) -> Result<(), FsError> {
    let join = |parent: &str| {
        if leaf.is_empty() {
            alloc::string::String::from(parent)
        } else {
            alloc::format!("{}/{}", parent, leaf)
        }
    };
    let src = join(source);
    let dst = join(target);
    if scope(&src) != scope(&dst) || cache_builder(&src) != cache_builder(&dst) {
        return Err(FsError::PermissionDenied);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mixed_case_and_directory_boundaries() {
        assert_eq!(scope("/System/etc/PrINter.conf"), Some(SYSTEM_PARENT));
        assert_eq!(scope("/System/etc/printer.conf-other"), None);
        for p in [
            "/System/var/LXE/db/entry",
            "/system/var/lxe/rootfs/etc/profile",
            "/System/var/lxe/rootfs/tmp/../usr/bin/gcc",
        ] {
            assert_eq!(scope(p), Some(LINUX_RUNTIME));
        }
        for p in [
            "/System/var/wxe/db",
            "/System/var/wxe/drive_c/Program Files/Common Files/Service.exe",
            "/System/var/wxe/drive_c/program files (x86)/COMMON FILES/bin",
            "/System/var/WXE/drive_C/Windows/./sysWOW64/kernel32.dll",
            "//System/VAR/wxe/drive_c/windows/SYSTEM32",
        ] {
            assert_eq!(scope(p), Some(WINDOWS_RUNTIME));
        }
        for p in [
            "/System/var/wxe/drive_c/Windows/Temp/test",
            "/System/var/wxe/drive_c/Users/Documents",
            "/System/var/lxe/rootfs/home/user/doc",
            "/System/var/lxe/rootfs/root/.cache",
            "/System/var/lxe/cache/file",
            "/System/var/lxe-alt/rootfs/usr",
        ] {
            assert_eq!(scope(p), None);
        }
    }
}
