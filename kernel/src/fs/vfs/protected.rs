//! Additional gates for machine-wide runtime maintenance. Existing DAC checks
//! remain in force. Classify the backing path after private mount translation.
use super::{vfs_lock, FileDescriptor, FsError};
use crate::syscall::handlers::authorization::{self, APPLICATIONS, LINUX_RUNTIME, OWN_DRIVERS, WINDOWS_RUNTIME};

const SYSTEM_PARENT: u32 = u32::MAX;

/// Folders of `/` that ship with the system, beside those with rules of their own.
const SHIPPED: [&str; 5] = ["boot", "Libraries", "media", "install", "src"];

const IMAGES: [(&str, u32); 17] = [
    ("/Applications/Management/LXE Manager.app/LXE Manager", 1),
    ("/Applications/App Store.app/App Store", 2),
    ("/Applications/Terminal.app/Terminal", 3),
    ("/Applications/anyMail.app/anyMail", 7),
    ("/Applications/Calendar.app/Calendar", 8),
    ("/Applications/Contacts.app/Contacts", 9),
    ("/System/Accounts.app/Accounts", 10),
    ("/System/bin/keyringd", 11),
    ("/System/bin/spoold", 12),
    ("/System/bin/driverctl", 13),
    ("/Applications/Settings.app/Settings", 14),
    ("/System/bin/mxe", 15),
    ("/Applications/anyOS Studio.app/anyOS Studio", 16),
    ("/System/certdialog", 17),
    ("/System/bin/contactsd", 18),
    ("/System/bin/certd", 19),
    ("/System/bin/anypkg", 20),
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

/// Whether every process may run the code of this library. Only administrators
/// change such files.
pub(crate) fn shared_library(path: &str) -> bool {
    matches!(super::tmpfs::route(path), super::tmpfs::Route::Native) && scope(path) == Some(SYSTEM_PARENT)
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
        // The folder itself, or an application or a folder in it.
        return Some(if parts.next().is_none() { SYSTEM_PARENT } else { APPLICATIONS });
    }
    // Data that macOS programs of all users share, `/Library/KIND/MAKER`. In the
    // folder of a maker its own rights decide.
    if system.eq_ignore_ascii_case("Library") {
        return parts.nth(2).is_none().then_some(APPLICATIONS);
    }
    // The boot volume and shared libraries run in every process.
    if SHIPPED.iter().any(|d| system.eq_ignore_ascii_case(d)) {
        return Some(SYSTEM_PARENT);
    }
    if !system.eq_ignore_ascii_case("System") {
        // Only administrators change what is directly in `/`. Below, the rights
        // of the folder decide, as in `/Users`, `/tmp` and other volumes.
        return parts.next().is_none().then_some(SYSTEM_PARENT);
    }
    let Some(var) = parts.next() else {
        return Some(SYSTEM_PARENT);
    };
    // Programs, drivers, settings of the machine and their folders belong to
    // administrators. Only shared data of users is open.
    if ["shared", "user_mimetypes.json"].iter().any(|d| d.eq_ignore_ascii_case(var)) {
        return None;
    }
    // Only the kernel writes there, for somebody who may install drivers.
    if var.eq_ignore_ascii_case("Drivers") && parts.next().is_some_and(|d| d.eq_ignore_ascii_case("dev")) {
        return Some(OWN_DRIVERS);
    }
    if !var.eq_ignore_ascii_case("var") {
        return Some(SYSTEM_PARENT);
    }
    let Some(env) = parts.next() else {
        return Some(SYSTEM_PARENT);
    };
    // Everybody checks servers with these files.
    if env.eq_ignore_ascii_case("certificates") {
        return Some(SYSTEM_PARENT);
    }
    if env.eq_ignore_ascii_case("lxe") {
        let Some(dir) = parts.next() else {
            return Some(LINUX_RUNTIME);
        };
        // An approved installation takes packages from the cache.
        if ["db", "cache"].iter().any(|d| d.eq_ignore_ascii_case(dir)) {
            return Some(LINUX_RUNTIME);
        }
        // Programs without an approval download into the folder of their
        // installation. LXE checks what they leave there.
        if dir.eq_ignore_ascii_case("staging") {
            return parts.nth(1).is_none().then_some(LINUX_RUNTIME);
        }
        if !dir.eq_ignore_ascii_case("rootfs") {
            return None;
        }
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
        // Downloads are checked in the cache and then unpacked for all users.
        if ["db", "cache"].iter().any(|d| d.eq_ignore_ascii_case(dir)) {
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

/// Everyone keeps the list of permissions given to their own apps, but only
/// through the question of the system and Settings. An app must not allow itself
/// what was refused.
fn may_grant(path: &str, uid: u16) -> bool {
    use crate::task::capabilities::CAP_MANAGE_PERMS;
    own_grants(path, uid) && crate::task::scheduler::current_thread_capabilities() & CAP_MANAGE_PERMS != 0
}

fn own_grants(path: &str, uid: u16) -> bool {
    let Some(rest) = path.strip_prefix("/System/users/perm/") else { return false };
    let mut parts = rest.split('/');
    parts.next().is_some_and(|dir| dir == alloc::format!("{}", uid)) && parts.all(|p| p != "..")
}

fn enforce(action: Option<u32>, tools: &[&str]) -> Result<(), FsError> {
    if let Some(action) = action {
        if action == APPLICATIONS {
            return if authorization::applications() { Ok(()) } else { Err(FsError::PermissionDenied) };
        }
        if !authorization::allowed(action)
            && (tools.is_empty() || !authorization::cache_worker(tools))
        {
            return Err(FsError::PermissionDenied);
        }
    }
    Ok(())
}

pub(super) fn change(path: &str) -> Result<(), FsError> {
    super::confined::change(path)?;
    super::fat_drive::change(path)?;
    if may_grant(path, crate::task::scheduler::current_thread_uid()) {
        return Ok(());
    }
    enforce(scope(path), cache_builder(path))
}

pub(super) fn descriptor(slot: FileDescriptor) -> Result<(), FsError> {
    // Re-check at write time. An open description can survive a grant,
    // a rename or transfer to a different process.
    let uid = crate::task::scheduler::current_thread_uid();
    let (action, tools) = {
        let guard = vfs_lock();
        let file = guard
            .as_ref()
            .and_then(|fs| fs.open_files.get(slot as usize))
            .and_then(Option::as_ref)
            .ok_or(FsError::BadFd)?;
        let path = file.name();
        // Files without a place in the tree have no folder to protect.
        if !path.contains('/') || may_grant(path, uid) {
            return Ok(());
        }
        (scope(path), cache_builder(path))
    };
    enforce(action, tools)
}

/// Nobody may cover a system folder with another volume, or uncover it.
pub(super) fn mount(path: &str) -> Result<(), FsError> {
    enforce(scope(path).filter(|s| matches!(*s, SYSTEM_PARENT | APPLICATIONS)), &[])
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
    if !same_scope(&src, &dst) {
        return Err(FsError::PermissionDenied);
    }
    Ok(())
}

pub(super) fn same_scope(a: &str, b: &str) -> bool {
    scope(a) == scope(b) && cache_builder(a) == cache_builder(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn own_permission_lists() {
        assert!(own_grants("/System/users/perm/1000", 1000));
        assert!(own_grants("/System/users/perm/1000/com.anyos.store", 1000));
        for p in ["/System/users/perm", "/System/users/perm/1001/a", "/System/users/perm/1000/../0/a", "/System/users/passwd"] {
            assert!(!own_grants(p, 1000), "{p}");
        }
    }
    #[test]
    fn mixed_case_and_directory_boundaries() {
        assert_eq!(scope("/System/etc/PrINter.conf"), Some(SYSTEM_PARENT));
        for p in [
            "/System", "/system/init", "/System/Drivers/nt/a/b.sys", "/System/bin/ls",
            "/System/etc/svc/logd", "/System/users/passwd", "/boot/kernel.bin", "/Libraries/libfont.so",
            "/System/shared/../lib/x", "/hello", "/Users", "/tmp", "/tmp/../x", "/Applications", "/media/a", "/SRC/a/b",
            "/Applications/Terminal.app/Terminal", "/Applications/terminal.app",
        ] {
            assert_eq!(scope(p), Some(SYSTEM_PARENT), "{p}");
        }
        for p in ["/Applications/A.app", "/Library", "/library/Fonts", "/Library/Application Support/Maker", "/Library/a/b/c/..", "/applications/B/c.app/Info.conf", "/Applications/.mxe-7", "/Applications/Terminal.app/x"] {
            assert_eq!(scope(p), Some(APPLICATIONS), "{p}");
        }
        for p in ["/System/Drivers/dev", "/system/drivers/DEV/list"] {
            assert_eq!(scope(p), Some(OWN_DRIVERS), "{p}");
        }
        for p in ["/System/var/certificates", "/system/var/Certificates/a", "/System/Drivers", "/System/Drivers/devices/a", "/System/Drivers/modules/dev"] {
            assert_eq!(scope(p), Some(SYSTEM_PARENT), "{p}");
        }
        for p in ["/System/shared/vmmanager/layout.conf", "/System/user_mimetypes.json", "/Users/a/System/x", "/tmp/x", "/dev/null", "/mnt/usb/x", "/data/x", "/Library/Application Support/Maker/x"] {
            assert_eq!(scope(p), None, "{p}");
        }
        for p in [
            "/System/var/LXE/db/entry",
            "/System/var/lxe/cache",
            "/system/var/lxe/Cache/bookworm/file",
            "/System/var/lxe/staging",
            "/System/var/lxe/staging/7",
            "/system/var/lxe/rootfs/etc/profile",
            "/System/var/lxe/rootfs/tmp/../usr/bin/gcc",
        ] {
            assert_eq!(scope(p), Some(LINUX_RUNTIME));
        }
        for p in [
            "/System/var/wxe/db",
            "/System/var/wxe/cache",
            "/System/var/WXE/Cache/microsoft/a.zip",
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
            "/System/var/lxe/staging/7/0",
            "/System/var/lxe-alt/rootfs/usr",
        ] {
            assert_eq!(scope(p), None);
        }
    }
}
