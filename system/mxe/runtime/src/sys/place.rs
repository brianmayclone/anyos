//! Programs of the system at the places where macOS programs look for them.
//! anyOS has its own programs elsewhere, those of MXE are in its library folder.
use std::borrow::Cow;
use std::ffi::{c_char, CStr, CString};

const FOLDERS: [&[u8]; 4] = [b"/bin/", b"/usr/bin/", b"/sbin/", b"/usr/sbin/"];
/// One shell stands for all of them.
const SHELLS: [&[u8]; 5] = [b"bash", b"zsh", b"dash", b"ksh", b"sh"];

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

pub fn find(path: &CStr) -> Cow<'_, CStr> {
    let name = path.to_bytes();
    if name.starts_with(b"/System/Library/") {
        return framework(path);
    }
    let Some(folder) = FOLDERS.iter().find(|f| name.starts_with(f)) else {
        // The folders themselves, which anyOS does not have.
        if !FOLDERS.iter().any(|f| &f[..f.len() - 1] == name) || exists(path) {
            return Cow::Borrowed(path);
        }
        let own = [crate::dyld::library_root().as_bytes(), name].concat();
        return CString::new(own).ok().filter(|p| exists(p)).map_or(Cow::Borrowed(path), Cow::Owned);
    };
    let errno = unsafe { *libc::__errno_location() };
    let own = |name: &[u8]| CString::new([crate::dyld::library_root().as_bytes(), name].concat()).ok().filter(|p| exists(p));
    let found = own(name).or_else(|| SHELLS.contains(&&name[folder.len()..]).then(|| own(b"/bin/sh")).flatten());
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
