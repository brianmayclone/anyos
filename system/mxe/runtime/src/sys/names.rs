//! File names with accents. For macOS "ä" and "a" with a mark are the same name,
//! and many programs take names apart before they use them. anyOS compares
//! bytes, and its names are usually composed.
use std::borrow::Cow;
use std::ffi::{c_char, CStr, CString};

const PAIRS: &[(u32, u32, u32)] = &include!("names.in");
const HANGUL: u32 = 0xAC00;
const LEAD: u32 = 0x1100;
const VOWEL: u32 = 0x1161;
const TAIL: u32 = 0x11A7;

fn pair(a: char, b: char) -> Option<char> {
    let (x, y) = (a as u32, b as u32);
    if (LEAD..LEAD + 19).contains(&x) && (VOWEL..VOWEL + 21).contains(&y) {
        return char::from_u32(HANGUL + ((x - LEAD) * 21 + y - VOWEL) * 28);
    }
    if (HANGUL..HANGUL + 11172).contains(&x) && (x - HANGUL) % 28 == 0 && (TAIL + 1..TAIL + 28).contains(&y) {
        return char::from_u32(x + y - TAIL);
    }
    PAIRS.iter().find(|p| (p.1, p.2) == (x, y)).and_then(|p| char::from_u32(p.0))
}

fn composed(text: &str) -> String {
    let mut out: Vec<char> = Vec::with_capacity(text.len());
    for c in text.chars() {
        match out.last().and_then(|&last| if c.is_ascii() { None } else { pair(last, c) }) {
            Some(whole) => *out.last_mut().unwrap() = whole,
            None => out.push(c),
        }
    }
    out.into_iter().collect()
}

fn take_apart(c: char, out: &mut String) {
    let n = c as u32;
    if (HANGUL..HANGUL + 11172).contains(&n) {
        let n = n - HANGUL;
        out.extend([LEAD + n / 588, VOWEL + n % 588 / 28].into_iter().chain((n % 28 != 0).then(|| TAIL + n % 28)).filter_map(char::from_u32));
    } else if let Ok(i) = PAIRS.binary_search_by_key(&n, |p| p.0) {
        take_apart(char::from_u32(PAIRS[i].1).unwrap(), out);
        out.extend(char::from_u32(PAIRS[i].2));
    } else {
        out.push(c);
    }
}

fn exists(path: &CStr) -> bool {
    let mut s = std::mem::MaybeUninit::uninit();
    unsafe { libc::lstat(path.as_ptr(), s.as_mut_ptr()) == 0 }
}

/// macOS has no `/proc` and no `/sys`. Programs that also run on Linux look there
/// first, and would find MXE instead of themselves. The name in place of these
/// leads nowhere.
fn foreign(path: &[u8]) -> Option<CString> {
    let below = |folder: &[u8]| path.strip_prefix(folder).is_some_and(|rest| matches!(rest.first(), None | Some(b'/')));
    (below(b"/proc") || below(b"/sys")).then(|| CString::new([b"/.not-on-macos", path].concat()).ok()).flatten()
}

/// Whose folders this program uses. A changed `HOME` leads to no other account.
fn account() -> Option<&'static libuserdirs::Account> {
    static ACCOUNT: std::sync::OnceLock<Option<libuserdirs::Account>> = std::sync::OnceLock::new();
    ACCOUNT.get_or_init(|| libuserdirs::Account::new(unsafe { libc::getuid() } as u16, &std::env::var("HOME").ok()?)).as_ref()
}

/// Some programs have `~/Movies` built in. The folder is called Videos here.
fn movies(path: &CStr) -> Option<CString> {
    CString::new(libuserdirs::mac::real(path.to_str().ok()?, account()?)?).ok()
}

/// The name under which this file exists, or the one for a new file.
pub fn find(path: &CStr) -> Cow<'_, CStr> {
    if let Some(path) = foreign(path.to_bytes()) {
        return Cow::Owned(path);
    }
    if let Some(path) = movies(path) {
        let found = find(&path).into_owned();
        return Cow::Owned(found);
    }
    if path.to_bytes().is_ascii() {
        return Cow::Borrowed(path);
    }
    let Ok(text) = path.to_str() else { return Cow::Borrowed(path) };
    let errno = unsafe { *libc::__errno_location() };
    let find = || {
        if exists(path) {
            return None;
        }
        let whole = CString::new(composed(text)).ok()?;
        let mut parts = String::new();
        text.chars().for_each(|c| take_apart(c, &mut parts));
        let parts = CString::new(parts).ok()?;
        if !exists(&whole) && exists(&parts) {
            return Some(parts);
        }
        // A new file in a folder whose name is not composed.
        let folder = |p: &CStr| {
            let b = p.to_bytes();
            b.iter().rposition(|c| *c == b'/').and_then(|n| CString::new(&b[..n.max(1)]).ok()).is_none_or(|p| exists(&p))
        };
        (folder(&whole) || !folder(path)).then_some(whole)
    };
    let found = find();
    unsafe { *libc::__errno_location() = errno };
    found.map_or(Cow::Borrowed(path), Cow::Owned)
}

/// The same for an argument of a C function, which may be null.
pub unsafe fn with<T>(path: *const c_char, f: impl FnOnce(*const c_char) -> T) -> T {
    match () {
        () if path.is_null() => f(path),
        () if crate::debug() => told(find(CStr::from_ptr(path)).as_ref(), f),
        () => f(find(CStr::from_ptr(path)).as_ptr()),
    }
}

/// With `MXE_DEBUG=1`, names the files that a program may not use as it wants, with 2 all of them.
unsafe fn told<T>(path: &CStr, f: impl FnOnce(*const c_char) -> T) -> T {
    let error = libc::__errno_location();
    let before = std::mem::replace(&mut *error, 0);
    let result = f(path.as_ptr());
    let each = crate::NAME_FILES.load(std::sync::atomic::Ordering::Relaxed);
    if each && matches!(*error, 0 | libc::ENOENT) {
        let missing = *error;
        eprintln!("mxe: {}{}", path.to_string_lossy(), if missing == 0 { "" } else { ": not found" });
        *error = missing;
    }
    match *error {
        0 => *error = before,
        libc::ENOENT => {}
        e => {
            let mut s: libc::stat = std::mem::zeroed();
            let _ = libc::lstat(path.as_ptr(), &mut s);
            crate::debug!("{}: {} (mode {:o})", path.to_string_lossy(), std::io::Error::from_raw_os_error(e), s.st_mode);
            *error = e;
        }
    }
    result
}

macro_rules! plain {
    ($($name:ident($($more:ident: $t:ty),*) -> $r:ty;)*) => {
        $(pub unsafe extern "C" fn $name(path: *const c_char $(, $more: $t)*) -> $r {
            with(path, |path| libc::$name(path $(, $more as _)*))
        })*
    };
}
plain! {
    mkdir(mode: u16) -> i32;
    rmdir() -> i32;
    unlink() -> i32;
    remove() -> i32;
    chmod(mode: u16) -> i32;
    chown(user: u32, group: u32) -> i32;
    lchown(user: u32, group: u32) -> i32;
    truncate(size: i64) -> i32;
    mkfifo(mode: u16) -> i32;
}
/// macOS names the zone of the computer by the target of `/etc/localtime`.
pub unsafe extern "C" fn readlink(path: *const c_char, out: *mut c_char, size: usize) -> isize {
    if !path.is_null() && matches!(CStr::from_ptr(path).to_bytes(), b"/etc/localtime" | b"/private/etc/localtime") {
        if let Ok(zone) = std::env::var("MXE_ZONE") {
            let target = format!("/var/db/timezone/zoneinfo/{zone}");
            let len = target.len().min(size);
            std::ptr::copy_nonoverlapping(target.as_ptr(), out as *mut u8, len);
            return len as isize;
        }
    }
    super::place::with_companion(path, |path| libc::readlink(path, out, size))
}
pub unsafe extern "C" fn rename(from: *const c_char, to: *const c_char) -> i32 {
    with(from, |from| with(to, |to| libc::rename(from, to)))
}
pub unsafe extern "C" fn link(from: *const c_char, to: *const c_char) -> i32 {
    with(from, |from| with(to, |to| {
        // macOS follows a symbolic link here, Linux does not.
        libc::linkat(libc::AT_FDCWD, from, libc::AT_FDCWD, to, libc::AT_SYMLINK_FOLLOW)
    }))
}
/// The target stays as it is, it may not exist yet.
pub unsafe extern "C" fn symlink(target: *const c_char, path: *const c_char) -> i32 {
    with(path, |path| libc::symlink(target, path))
}
