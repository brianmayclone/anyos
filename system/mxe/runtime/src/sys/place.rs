//! Programs of the system at the places where macOS programs look for them.
//! anyOS has its own programs elsewhere, those of MXE are in its library folder.
use std::borrow::Cow;
use std::ffi::{c_char, CStr, CString};

const FOLDERS: [&[u8]; 4] = [b"/bin/", b"/usr/bin/", b"/sbin/", b"/usr/sbin/"];
/// One shell stands for all of them.
const SHELLS: [&[u8]; 5] = [b"bash", b"zsh", b"dash", b"ksh", b"sh"];

/// `/usr/bin/toybox` goes by the name that it is started with.
const TOOLS: [&[u8]; 109] = [
    b"[", b"awk", b"base64", b"basename", b"bunzip2", b"bzcat", b"cal", b"cat", b"chgrp", b"chmod", b"chown",
    b"cksum", b"clear", b"cmp", b"comm", b"cp", b"cpio", b"crc32", b"cut", b"date", b"dd", b"df", b"diff",
    b"dirname", b"du", b"echo", b"egrep", b"env", b"expand", b"expr", b"false", b"fgrep", b"file", b"find",
    b"flock", b"fmt", b"fold", b"grep", b"groups", b"gunzip", b"gzip", b"head", b"hostname", b"iconv", b"id",
    b"install", b"kill", b"link", b"ln", b"logname", b"ls", b"md5sum", b"mkdir", b"mkfifo", b"mktemp", b"mv",
    b"nice", b"nl", b"nohup", b"od", b"paste", b"patch", b"printenv", b"printf", b"pwd", b"readlink",
    b"realpath", b"rev", b"rm", b"rmdir", b"sed", b"seq", b"sha1sum", b"sha224sum", b"sha256sum",
    b"sha384sum", b"sha3sum", b"sha512sum", b"sleep", b"sort", b"split", b"stat", b"strings", b"sync", b"tac",
    b"tail", b"tar", b"tee", b"test", b"time", b"timeout", b"touch", b"tr", b"true", b"truncate", b"tty",
    b"uname", b"uniq", b"unlink", b"uudecode", b"uuencode", b"uuidgen", b"wc", b"which", b"whoami", b"xargs",
    b"xxd", b"yes", b"zcat",
];

fn exists(path: &CStr) -> bool {
    unsafe { libc::access(path.as_ptr(), libc::F_OK) == 0 }
}

/// anyOS has no frameworks at this place.
fn framework(path: &CStr) -> Cow<'_, CStr> {
    let Ok(name) = path.to_str() else { return Cow::Borrowed(path) };
    let errno = unsafe { *libc::__errno_location() };
    let root = crate::dyld::library_root();
    let found = CString::new(format!("{root}{}", crate::dyld::unversioned(name))).ok().filter(|p| exists(p));
    unsafe { *libc::__errno_location() = errno };
    found.map_or(Cow::Borrowed(path), Cow::Owned)
}

/// Programs with a library for fonts of their own (Fontconfig) read this folder;
/// the fonts of anyOS are elsewhere.
fn font(path: &CStr) -> Option<CString> {
    let rest = path.to_bytes().strip_prefix(b"/System/Library/Fonts")?;
    if !rest.is_empty() && rest[0] != b'/' {
        return None;
    }
    let folder = std::env::var("MXE_FONTS").unwrap_or_else(|_| "/System/fonts".to_owned());
    CString::new([folder.as_bytes(), rest].concat()).ok()
}

pub fn find(path: &CStr) -> Cow<'_, CStr> {
    let name = path.to_bytes();
    if let Some(path) = font(path) {
        return Cow::Owned(path);
    }
    if name.starts_with(b"/System/Library/") {
        return framework(path);
    }
    if name.starts_with(b"/Library/Frameworks/") {
        return companion(path);
    }
    let own = |name: &[u8]| CString::new([crate::dyld::library_root().as_bytes(), name].concat()).ok().filter(|p| exists(p));
    let Some(folder) = FOLDERS.iter().find(|f| name.starts_with(f)) else {
        // Use bundled data and command directories only when absent on the system.
        if name != b"/usr/share/zoneinfo/UTC" && !FOLDERS.iter().any(|f| &f[..f.len() - 1] == name) {
            return Cow::Borrowed(path);
        }
        let errno = unsafe { *libc::__errno_location() };
        let missing = !exists(path) && unsafe { *libc::__errno_location() == libc::ENOENT };
        let found = if missing { own(name) } else { None };
        unsafe { *libc::__errno_location() = errno };
        return found.map_or(Cow::Borrowed(path), Cow::Owned);
    };
    let errno = unsafe { *libc::__errno_location() };
    let tool = &name[folder.len()..];
    let found = own(name).or_else(|| {
        if tool == b"aos" {
            return Some(crate::aos::PROGRAM.to_owned()).filter(|p| exists(p));
        }
        let program: &[u8] = if SHELLS.contains(&tool) { b"/bin/sh" } else if !folder.ends_with(b"sbin/") && TOOLS.contains(&tool) { b"/usr/bin/toybox" } else { return None };
        own(program)
    });
    unsafe { *libc::__errno_location() = errno };
    found.map_or(Cow::Borrowed(path), Cow::Owned)
}

/// The same for an argument of a C function, which may be null.
pub unsafe fn with<T>(path: *const c_char, f: impl FnOnce(*const c_char) -> T) -> T {
    if path.is_null() || *path != b'/' as c_char {
        return super::names::with(path, f);
    }
    super::names::with(find(CStr::from_ptr(path)).as_ptr(), f)
}

fn companion(path: &CStr) -> Cow<'_, CStr> {
    let errno = unsafe { *libc::__errno_location() };
    let found = path.to_str().ok().and_then(crate::dyld::private_framework).and_then(|p| CString::new(p).ok());
    unsafe { *libc::__errno_location() = errno };
    found.map_or(Cow::Borrowed(path), Cow::Owned)
}

/// Link queries must not substitute a system command with its MXE implementation.
pub unsafe fn with_companion<T>(path: *const c_char, f: impl FnOnce(*const c_char) -> T) -> T {
    if path.is_null() || !CStr::from_ptr(path).to_bytes().starts_with(b"/Library/Frameworks/") {
        return super::names::with(path, f);
    }
    super::names::with(companion(CStr::from_ptr(path)).as_ptr(), f)
}
