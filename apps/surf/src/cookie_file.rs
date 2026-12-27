//! Keeps the lasting cookies in the home folder of the user.
//!
//! The writer of the disk cache calls `save` now and then, and Surf does when
//! it ends. What a page set in the last seconds before a crash may be lost.

use alloc::string::String;
use anyos_std::fs;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::http::CookieJar;

static BUSY: AtomicBool = AtomicBool::new(false);
static mut JAR: Option<CookieJar> = None;

fn path() -> String {
    let mut path = libwebview::js::storage_folder();
    path.push_str("/cookies.dat");
    path
}

/// The jar of this window with the cookies of earlier ones. Call this once,
/// before other threads exist.
pub(crate) fn open() -> CookieJar {
    let jar = CookieJar::new();
    if let Ok(text) = fs::read_to_string(&path()) {
        jar.restore(&text);
    }
    // SAFETY: no other thread runs yet, and nothing changes it later.
    unsafe { *core::ptr::addr_of_mut!(JAR) = Some(jar.clone()) };
    jar
}

/// Write what has changed before the program ends.
pub(crate) fn finish() {
    // Another thread may be about to write. It would not get to the end.
    for _ in 0..200 {
        if !BUSY.load(Ordering::Acquire) {
            break;
        }
        anyos_std::process::sleep(5);
    }
    save();
}

/// Write what has changed.
pub(crate) fn save() {
    // SAFETY: only `open` writes it.
    let Some(jar) = (unsafe { (*core::ptr::addr_of!(JAR)).as_ref() }) else { return };
    if BUSY.swap(true, Ordering::Acquire) {
        return;
    }
    if !jar.is_changed() {
        BUSY.store(false, Ordering::Release);
        return;
    }
    let path = path();
    let text = jar.update(&fs::read_to_string(&path).unwrap_or_default());
    // Never leave half a file behind.
    let new = alloc::format!("{path}.{}", anyos_std::process::getpid());
    if fs::write_bytes(&new, text.as_bytes()).is_ok() && fs::rename(&new, &path) != 0 {
        fs::unlink(&path);
        fs::rename(&new, &path);
    }
    BUSY.store(false, Ordering::Release);
}

/// Delete all cookies and what sites stored on this computer.
pub(crate) fn delete_all(jar: &CookieJar) {
    jar.clear();
    libwebview::js::forget_sessions();
    let folder = libwebview::js::storage_folder();
    if let Ok(files) = fs::read_dir(&folder) {
        for file in files {
            fs::unlink(&alloc::format!("{folder}/{}", file.name));
        }
    }
}
