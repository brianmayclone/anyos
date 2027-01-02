//! Additional gates for machine-wide runtime maintenance. Existing DAC checks
//! remain in force, except where `maintains` says so. Classify the backing path
//! after private mount translation.
use super::{vfs_lock, FileDescriptor, FsError};
use crate::syscall::handlers::authorization::{self, APPLICATIONS, LINUX_RUNTIME, OWN_DRIVERS, WINDOWS_RUNTIME};

const SYSTEM_PARENT: u32 = u32::MAX;
/// Not even an administrator writes there, see `drivers::module::kept`.
const KERNEL_ONLY: u32 = u32::MAX - 1;

pub(crate) const SCREENSHOT: u32 = 22;
pub(crate) const VNCD: u32 = 23;
pub(crate) const RDPD: u32 = 24;
pub(crate) const DOCK: u32 = 25;
pub(crate) const SESSIONHOST: u32 = 26;
pub(crate) const NOTIFYD: u32 = 27;
pub(crate) const VDAGENT: u32 = 28;
pub(crate) const DRIVER_ASSISTANCE: u32 = 30;
pub(crate) const AXE_HOST: u32 = 31;
pub(crate) const LOGIN: u32 = 32;
pub(crate) const LXEGUI: u32 = 21;
pub(crate) const MXE_HOST_TOOL: u32 = 15;
pub(crate) const SETTINGS: u32 = 14;

/// Folders of `/` that ship with the system, beside those with rules of their own.
const SHIPPED: [&str; 5] = ["boot", "Libraries", "media", "install", "src"];

const IMAGES: [(&str, u32); 30] = [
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
    ("/Applications/Settings.app/Settings", SETTINGS),
    ("/System/bin/mxe", MXE_HOST_TOOL),
    ("/Applications/anyOS Studio.app/anyOS Studio", 16),
    ("/System/certdialog", 17),
    ("/System/bin/contactsd", 18),
    ("/System/bin/certd", 19),
    ("/System/bin/anypkg", 20),
    ("/System/bin/lxegui", LXEGUI),
    ("/Applications/Screenshot.app/Screenshot", SCREENSHOT),
    ("/System/bin/vncd", VNCD),
    ("/System/bin/rdpd", RDPD),
    ("/System/compositor/dock", DOCK),
    ("/System/Sessionhost", SESSIONHOST),
    ("/System/notifyd", NOTIFYD),
    ("/System/bin/vdagent", VDAGENT),
    ("/Applications/Remote Driver Assistance.app/Remote Driver Assistance", DRIVER_ASSISTANCE),
    ("/System/bin/confd", 29),
    ("/System/bin/axe", AXE_HOST),
    ("/System/login", LOGIN),
    ("/Applications/Finder.app/Finder", 33),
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

/// Whether only administrators put programs at this place.
pub(crate) fn fixed_place(path: &str) -> bool {
    matches!(super::tmpfs::route(path), super::tmpfs::Route::Native) && matches!(scope(path), Some(SYSTEM_PARENT | APPLICATIONS))
}

/// Whether this belongs to the Linux environment of all accounts. Only
/// administrators change it, and whoever has the approval of one.
pub(crate) fn linux_software(path: &str) -> bool {
    matches!(super::tmpfs::route(path), super::tmpfs::Route::Native) && scope(path) == Some(LINUX_RUNTIME) && path.starts_with("/System/var/lxe/rootfs/")
}

/// Whether this belongs to the Windows environment of all accounts. Only root
/// and approved installations change it.
pub(crate) fn windows_software(path: &str) -> bool {
    matches!(super::tmpfs::route(path), super::tmpfs::Route::Native) && scope(path) == Some(WINDOWS_RUNTIME) && setup_area(path)
}

/// Whether this belongs to the environment that all Windows programs share.
pub(crate) fn shared_windows(path: &str) -> bool {
    scope(path) == Some(WINDOWS_RUNTIME)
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
    // The highest number that an account had
    if var.eq_ignore_ascii_case("users") && parts.clone().next().is_some_and(|f| f.eq_ignore_ascii_case("highest-uid")) {
        return Some(KERNEL_ONLY);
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
    // The visit of Remote Driver Assistance
    if env.eq_ignore_ascii_case("assist") {
        return Some(KERNEL_ONLY);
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
        // Android is unpacked here by the system. No Linux package brings it,
        // so the approval for an installation does not cover it. Scripts of
        // packages that root itself installs may still do everything.
        if top.eq_ignore_ascii_case("opt") && parts.next().is_some_and(android) {
            return Some(SYSTEM_PARENT);
        }
        // The kernel provides what is in here. Only shared memory with a name is
        // made by programs of all accounts.
        if top.eq_ignore_ascii_case("dev") {
            let shared = parts.next().is_some_and(|d| d.eq_ignore_ascii_case("shm")) && parts.next().is_some();
            return (!shared).then_some(LINUX_RUNTIME);
        }
        // Per-user files, volatile data and mount points are not system software.
        if [
            "tmp", "run", "proc", "home", "root", "mnt", "media",
        ]
        .iter()
        .any(|d| d.eq_ignore_ascii_case(top))
        {
            return None;
        }
        return Some(LINUX_RUNTIME);
    }
    if env.eq_ignore_ascii_case("wxe") {
        return windows_folders::shared(parts).then_some(WINDOWS_RUNTIME);
    }
    // Only administrators add something to the folder itself. Below, the rights
    // of the files decide.
    parts.next().is_none().then_some(SYSTEM_PARENT)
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

/// `axe` and its neighbours like `axe.new` while a new one is unpacked.
fn android(name: &str) -> bool {
    let name = name.as_bytes();
    name.get(..3).is_some_and(|n| n.eq_ignore_ascii_case(b"axe")) && matches!(name.get(3), None | Some(b'.'))
}

/// The folders around Android. An approved installation makes and fills them,
/// but it must not put others in their place: Android would move with them.
fn around_android(path: &str) -> bool {
    let path = super::path::normalize_path(path);
    let mut parts = path.split('/').filter(|p| !p.is_empty());
    let mut same = |name: &str| parts.next().map(|p| p.eq_ignore_ascii_case(name));
    same("System") == Some(true)
        && same("var") == Some(true)
        && same("lxe") == Some(true)
        && same("rootfs") != Some(false)
        && same("opt") != Some(false)
        && parts.next().is_none()
}

/// Before a name goes away or stands for something else: renaming on both
/// sides, deleting, a new link and a volume on top.
pub(super) fn replace(path: &str) -> Result<(), FsError> {
    enforce(path, around_android(path).then_some(SYSTEM_PARENT), &[])?;
    change(path)
}

/// What packages of Linux bring for all accounts. Folders with the data of
/// accounts and of running programs do not belong to it.
fn linux_base(path: &str) -> bool {
    if path.split('/').any(|p| p == "..") {
        return false;
    }
    let mut parts = path.split('/').filter(|p| !p.is_empty() && *p != ".");
    let is = |part: Option<&str>, names: &[&str]| part.is_some_and(|p| names.iter().any(|n| n.eq_ignore_ascii_case(p)));
    if !is(parts.next(), &["System"]) || !is(parts.next(), &["var"]) || !is(parts.next(), &["lxe"]) {
        return false;
    }
    let dir = parts.next();
    if !is(dir, &["rootfs"]) {
        return dir.is_none() || is(dir, &["db", "cache"]);
    }
    let (top, second) = (parts.next(), parts.next());
    if is(top, &["opt"]) && second.is_some_and(android) {
        return false;
    }
    // Only `/run` itself. The folders in it belong to the running services.
    if is(top, &["run"]) {
        return second.is_none();
    }
    !is(top, &["tmp", "dev", "sys", "proc", "home", "root", "mnt", "media"]) && !(is(top, &["var"]) && is(second, &["tmp"]))
}

/// The Debian tools that rebuild a cache in this folder. `change` limits the
/// names that they may use in folders with other files.
fn cache_folder(path: &str) -> &'static [&'static str] {
    let Some(name) = path.trim_start_matches('/').strip_prefix("System/var/lxe/rootfs/") else { return &[] };
    let below = |dir: &str| name.strip_prefix(dir).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
    let cache = match name {
        "etc" | "etc/ld.so.cache~" => "etc/ld.so.cache",
        "usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0/2.10.0" => "usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0/2.10.0/loaders.cache",
        "usr/share/glib-2.0/schemas" => "usr/share/glib-2.0/schemas/gschemas.compiled",
        _ if below("usr/share/mime") && !below("usr/share/mime/packages") => "usr/share/mime/mime.cache",
        _ if below("var/cache/fontconfig") => return &["/usr/bin/fc-cache"],
        _ => return &[],
    };
    cache_builder(&alloc::format!("/System/var/lxe/rootfs/{cache}"))
}

/// Whether the caller changes the Linux environment with permission right now.
/// Then the owners and modes of its files do not count: they belong to root,
/// whichever account installs. `path` must be the place that was reached, not
/// one that a link leads away from.
pub(crate) fn maintains(path: &str) -> bool {
    linux_base(path) && (authorization::linux_tool() || {
        let tools = cache_folder(path);
        !tools.is_empty() && authorization::cache_worker(tools)
    })
}

/// The same for the owner, mode and times of an entry. They are also set for
/// the folders with data of accounts, but not in them.
pub(crate) fn maintains_entry(path: &str) -> bool {
    path.trim_end_matches('/').rfind('/').is_some_and(|end| maintains(&path[..end]))
}

/// Everyone keeps the list of permissions given to their own apps, but only
/// through the question of the system and Settings. An app must not allow itself
/// what was refused.
fn may_grant(path: &str, uid: u16) -> bool {
    use crate::task::capabilities::CAP_MANAGE_PERMS;
    own_grants(path, uid) && crate::task::scheduler::current_thread_capabilities() & CAP_MANAGE_PERMS != 0
}

/// Settings of the computer that an administrator changes without a question.
/// Nothing in them names a program or an account.
fn may_set(path: &str) -> bool {
    ["language.conf", "timezone.conf", "network-time.conf"].iter().any(|name| path.strip_prefix("/System/settings/") == Some(*name))
        && authorization::allowed(SYSTEM_PARENT)
}

fn own_grants(path: &str, uid: u16) -> bool {
    let Some(rest) = path.strip_prefix("/System/users/perm/") else { return false };
    let mut parts = rest.split('/');
    parts.next().is_some_and(|dir| dir == alloc::format!("{}", uid)) && parts.all(|p| p != "..")
}

mod windows_folders;
#[cfg(any(test, feature = "kunit"))]
pub(crate) mod setup_tests;
#[cfg(feature = "kunit")]
pub(crate) mod places_test;

enum SetupOperation {
    CreateDirectory,
    RemoveDirectory { owner: u16, directory: bool, link: bool },
    Other,
}

fn setup_entry(path: &str, uid: u16, manages: bool, op: SetupOperation) -> bool {
    use crate::task::users::windows_setup::UID;
    if uid != UID || !manages {
        return false;
    }
    let Some((parent, name)) = path.rsplit_once('/') else { return false };
    if !parent.eq_ignore_ascii_case(super::windows_shared::DRIVE)
        || name.is_empty() || name.ends_with(['.', ' ']) || name.contains(['\\', ':', '\0'])
        || ["Windows", "Program Files", "Program Files (x86)", "ProgramData", "Users"]
            .iter().any(|reserved| name.eq_ignore_ascii_case(reserved))
    {
        return false;
    }
    matches!(op, SetupOperation::CreateDirectory |
        SetupOperation::RemoveDirectory { owner: UID, directory: true, link: false })
}

/// Only new directories. This is deliberately separate from change and replace.
pub(crate) fn setup_adds(path: &str) -> bool {
    use crate::task::users::windows_setup;
    let uid = crate::task::scheduler::current_thread_uid();
    uid == windows_setup::UID && setup_entry(path, uid, windows_setup::manages(), SetupOperation::CreateDirectory)
}

/// Setup may request a private directory, but cannot grant writes to other accounts.
pub(super) fn setup_mode(requested: Option<u16>) -> u16 {
    if requested == Some(0xf00) { 0xf00 } else { 0xf11 }
}

pub(super) fn setup_removes(path: &str, owner: u16, directory: bool, link: bool) -> bool {
    use crate::task::users::windows_setup;
    let op = if directory {
        SetupOperation::RemoveDirectory { owner, directory, link }
    } else {
        SetupOperation::Other
    };
    setup_entry(path, crate::task::scheduler::current_thread_uid(), windows_setup::manages(), op)
}


/// Whether an approved Windows installation may change this. It gets the shared
/// parts of drive C:, not the drive itself or the database of WXE beside it.
/// The rights of the files still count. A sandbox that it starts gets nothing.
fn setup_may(path: &str, uid: u16) -> bool {
    use crate::task::users::windows_setup;
    uid == windows_setup::UID && (windows_setup::manages() && setup_area(path) || windows_folders::service_profile(path))
}

fn setup_area(path: &str) -> bool {
    let path = super::path::normalize_path(path);
    let mut parts = path.split('/').filter(|s| !s.is_empty());
    ["System", "var", "wxe", "drive_c"].iter().all(|d| parts.next().is_some_and(|p| p.eq_ignore_ascii_case(d)))
        && parts.next().is_some_and(|top| {
            // These three folders themselves stay, only what is in them changes.
            ["Windows", "Program Files", "Program Files (x86)"].iter().any(|d| d.eq_ignore_ascii_case(top))
        })
        && parts.next().is_some()
}

/// Whether a sandbox of an approved installation keeps out here. Its files have
/// the same owner, so their rights alone would let it in.
fn setup_sandbox(path: &str, uid: u16) -> bool {
    use crate::task::users::windows_setup;
    uid == windows_setup::UID && !windows_setup::manages() && setup_area(path) && !open_to_sandbox(path, uid)
}

/// Its temporary files and the user settings of its account
fn open_to_sandbox(path: &str, uid: u16) -> bool {
    let path = super::path::normalize_path(path).to_ascii_lowercase();
    let Some(rest) = path.strip_prefix("/system/var/wxe/drive_c/windows/") else { return false };
    let inside = |folder: &str| rest.strip_prefix(folder).is_some_and(|r| r.len() > 1 && r.starts_with('/'));
    inside("temp") || inside(&alloc::format!("wxeregistry/80000001-{:08x}", uid))
}

/// Whether a question can be about this place: an application or something else
/// that all accounts share, or with `/` at the end what is in such a folder.
pub(crate) fn shared_place(path: &str) -> bool {
    let folder = path.strip_suffix('/');
    let place = folder.unwrap_or(path);
    let plain = place.starts_with('/')
        && place[1..].split('/').all(|part| !matches!(part, "" | "." | ".."))
        && !path.contains(|c: char| c.is_control());
    if place.eq_ignore_ascii_case("/Applications") || place.eq_ignore_ascii_case("/Library") {
        return folder.is_some();
    }
    plain && scope(place) == Some(APPLICATIONS)
}

fn enforce(path: &str, action: Option<u32>, tools: &[&str]) -> Result<(), FsError> {
    if let Some(action) = action {
        if action == KERNEL_ONLY {
            return if super::enter::internal() { Ok(()) } else { Err(FsError::PermissionDenied) };
        }
        if action == APPLICATIONS {
            return if authorization::applications(path) { Ok(()) } else { Err(FsError::PermissionDenied) };
        }
        // An administrator starts a program as root for this, after a question.
        // The kernel keeps the accounts while it runs a call of theirs.
        if action == SYSTEM_PARENT && crate::task::scheduler::current_thread_uid() != 0 && !super::enter::internal() {
            return Err(FsError::PermissionDenied);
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
    #[cfg(target_arch = "x86_64")]
    if crate::syscall::windows::hives::fixed(path) {
        return Err(FsError::PermissionDenied);
    }
    allowed_change(path)
}

/// A new folder takes nobody's place. So the first start of WXE can make the
/// folders around the registry before that exists.
pub(crate) fn new_folder(path: &str) -> Result<(), FsError> {
    #[cfg(target_arch = "x86_64")]
    if crate::syscall::windows::hives::hidden(path) {
        return Err(FsError::PermissionDenied);
    }
    allowed_change(path)
}

fn allowed_change(path: &str) -> Result<(), FsError> {
    super::confined::change(path)?;
    super::fat_drive::change(path)?;
    let uid = crate::task::scheduler::current_thread_uid();
    if may_grant(path, uid) || may_set(path) || setup_may(path, uid) {
        return Ok(());
    }
    if setup_sandbox(path, uid) {
        return Err(FsError::PermissionDenied);
    }
    enforce(path, scope(path), cache_builder(path))
}

pub(super) fn descriptor(slot: FileDescriptor) -> Result<(), FsError> {
    // Re-check at write time. An open description can survive a grant,
    // a rename or transfer to a different process.
    let uid = crate::task::scheduler::current_thread_uid();
    let (path, action, tools) = {
        let guard = vfs_lock();
        let file = guard
            .as_ref()
            .and_then(|fs| fs.open_files.get(slot as usize))
            .and_then(Option::as_ref)
            .ok_or(FsError::BadFd)?;
        let path = file.name();
        // Files without a place in the tree have no folder to protect.
        if !path.contains('/') || may_grant(path, uid) || may_set(path) || setup_may(path, uid) {
            return Ok(());
        }
        if setup_sandbox(path, uid) {
            return Err(FsError::PermissionDenied);
        }
        let action = scope(path);
        // Only an answer for one place needs it, and this runs for every write.
        let place = if action == Some(APPLICATIONS) { alloc::string::String::from(path) } else { Default::default() };
        (place, action, cache_builder(path))
    };
    enforce(&path, action, tools)
}

/// Nobody may cover a system folder with another volume, or uncover it.
pub(super) fn mount(path: &str) -> Result<(), FsError> {
    enforce(path, around_android(path).then_some(SYSTEM_PARENT), &[])?;
    enforce(path, scope(path).filter(|s| matches!(*s, SYSTEM_PARENT | APPLICATIONS | KERNEL_ONLY)), &[])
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
    #[cfg(target_arch = "x86_64")]
    if crate::syscall::windows::hives::fixed(&dst) {
        return Err(FsError::PermissionDenied);
    }
    if !same_scope(&src, &dst) {
        return Err(FsError::PermissionDenied);
    }
    Ok(())
}

pub(super) fn same_scope(a: &str, b: &str) -> bool {
    use crate::task::users::windows_setup::UID;
    // For approved installations, the database of WXE and drive C: itself are
    // not the same as the folders on it, although one approval covers all.
    let shared = scope(a);
    shared == scope(b) && cache_builder(a) == cache_builder(b)
        && (shared != Some(WINDOWS_RUNTIME) || crate::task::scheduler::current_thread_uid() != UID
            || (setup_area(a) == setup_area(b) && windows_folders::service_profile(a) == windows_folders::service_profile(b)))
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
    fn linux_base_without_data_of_accounts() {
        for p in ["System/var/lxe", "/System/var/lxe/db/a", "/system/VAR/lxe/Cache", "System/var/lxe/rootfs", "/System/var/lxe/rootfs/usr/share/doc/a",
            "/System/var/lxe/rootfs/var/lib/a/b", "/System/var/lxe/rootfs/homes", "/System/var/lxe/rootfs/run", "/System/var/lxe/rootfs//etc/./a"] {
            assert!(linux_base(p), "{p}");
        }
        for p in ["", "/", "/System", "/System/var", "/System/var/lxe-alt/rootfs/usr", "/System/var/wxe/db", "/Users/a", "/tmp/System/var/lxe",
            "/System/var/lxe/rootfs/home", "/System/var/lxe/rootfs/var/TMP", "/System/var/lxe/staging", "/System/var/lxe/staging/7/0", "/System/var/lxe/last-run/0", "/System/var/lxe/rootfs/home/lxe-1000",
            "/System/var/lxe/rootfs/Tmp/a", "/System/var/lxe/rootfs/root/.cache", "/System/var/lxe/rootfs/run/a", "/System/var/lxe/rootfs/var/tmp/a",
            "/System/var/lxe/rootfs/../../../etc", "/System/var/lxe/rootfs/usr/../home/a"] {
            assert!(!linux_base(p), "{p}");
        }
    }
    #[test]
    fn folders_of_cache_builders() {
        const ROOT: &str = "/System/var/lxe/rootfs/";
        let tools = |p: &str| cache_folder(&alloc::format!("{ROOT}{p}"));
        assert!(tools("etc").contains(&"/sbin/ldconfig"));
        assert_eq!(tools("usr/share/mime/image"), ["/usr/bin/update-mime-database"]);
        assert_eq!(tools("var/cache/fontconfig"), ["/usr/bin/fc-cache"]);
        for p in ["etc/passwd", "etc/ssl", "usr", "usr/share/mime/packages", "usr/share/mimes", "var/cache", "usr/share/glib-2.0"] {
            assert!(tools(p).is_empty(), "{p}");
        }
    }
    #[test]
    fn area_of_installations() {
        for p in [
            "/System/var/wxe/drive_c/Windows/System32/a.dll", "/system/VAR/wxe/Drive_C/windows/syswow64",
            "/System/var/wxe/drive_c/Program Files/Common Files/x", "/System/var/wxe/drive_c/Program Files (x86)/A",
        ] {
            assert!(setup_area(p), "{p}");
        }
        for p in [
            "/System/var/wxe/drive_c", "/System/var/wxe/drive_c/Windows", "/System/var/wxe/drive_c/Program Files/",
            "/System/var/wxe/db/drive-map", "/System/var/wxe/drive_c/Windows/../../db/drive-map",
            "/System/var/wxe/drive_c/Program Files/../../../../etc/x", "/System/var/wxe/drive_c/Users/a/x",
            "/System/var/wxe/drive_cc/Windows/a", "/System/bin/ls", "/Applications/A.app", "/boot/a",
        ] {
            assert!(!setup_area(p), "{p}");
        }
    }
    #[test]
    fn area_of_their_sandboxes() {
        const C: &str = "/System/var/wxe/drive_c/Windows";
        for p in ["Temp/a", "TEMP/a/b", "WXERegistry/80000001-00000384/KSoftware"] {
            assert!(open_to_sandbox(&alloc::format!("{C}/{p}"), 900), "{p}");
        }
        for p in [
            "Temp", "Temp/", "Temp/../System32/a", "Temporary/a", "System32/a", "WXERegistry", "WXERegistry/800000023/KSoftware",
            "WXERegistry/80000001-00000000/KSoftware", "WXERegistry/80000001-00000384",
        ] {
            assert!(!open_to_sandbox(&alloc::format!("{C}/{p}"), 900), "{p}");
        }
    }
    #[test]
    fn mixed_case_and_directory_boundaries() {
        assert_eq!(scope("/System/etc/PrINter.conf"), Some(SYSTEM_PARENT));
        for p in ["/System/var/assist", "/System/users/Highest-UID", "/system/VAR/Assist/visit", "/System/var/x/../assist/visit"] {
            assert_eq!(scope(p), Some(KERNEL_ONLY), "{p}");
        }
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
        for p in ["/System/var/lxe/rootfs/opt/axe", "/system/VAR/lxe/rootfs/Opt/AXE/tree/system/bin/linker64",
            "/System/var/lxe/rootfs/opt/axe.new/version", "/System/var/lxe/rootfs/usr/../opt/axe.old"] {
            assert_eq!(scope(p), Some(SYSTEM_PARENT), "{p}");
            assert!(!linux_base(p), "{p}");
        }
        for p in ["/System/var/lxe", "/system/VAR/lxe/rootfs/", "/System/var/lxe/rootfs/Opt", "/System/var/lxe/rootfs/usr/../opt/."] {
            assert!(around_android(p), "{p}");
            // Making and filling them stays part of an installation.
            assert_eq!(scope(p), Some(LINUX_RUNTIME), "{p}");
        }
        // exFAT keeps dots and spaces at the end, so these are other folders.
        for p in ["/System/var", "/System/var/lxe/db", "/System/var/lxe/rootfs/usr", "/System/var/lxe/rootfs/opt/google",
            "/System/var/lxe/rootfs/opt.", "/System/var/lxe/rootfs/opt ", "/System/var/lxe /rootfs/opt", "/mnt/System/var/lxe/rootfs/opt"] {
            assert!(!around_android(p), "{p}");
        }
        assert_eq!(scope("/System/var/lxe/rootfs/opt/axe."), Some(SYSTEM_PARENT));
        assert_eq!(scope("/System/var/lxe/rootfs/opt/axe "), Some(LINUX_RUNTIME));
        for p in ["/System/var/lxe/rootfs/opt", "/System/var/lxe/rootfs/opt/axel/a", "/System/var/lxe/rootfs/opt/google"] {
            assert_eq!(scope(p), Some(LINUX_RUNTIME), "{p}");
            assert!(linux_base(p), "{p}");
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
            "/System/var/lxe/rootfs/dev",
            "/System/var/lxe/rootfs/Dev/a",
            "/System/var/lxe/rootfs/dev/shm",
            "/System/var/lxe/rootfs/sys/fs/cgroup",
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
            "/System/var/lxe/rootfs/dev/shm/a",
            "/System/var/lxe/staging/7/0",
            "/System/var/lxe-alt/rootfs/usr",
        ] {
            assert_eq!(scope(p), None);
        }
    }
}
