//! Where installed products keep their package, receipt and lists.
//!
//! Products for all users have them in a folder of `Program Files (x86)`, where
//! only an administrator may write. A product that somebody without these rights
//! installs belongs to that account and keeps everything in its profile. The
//! worker runs as this account and gains nothing from it. Workers of an
//! administrator never look into a profile, since its owner can write there.
use alloc::{boxed::Box, format, string::String, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

const MACHINE: &str = "Program Files (x86)";
const PROFILE: &str = "AppData/Local/Microsoft/Installer";

static OWN: AtomicPtr<String> = AtomicPtr::new(core::ptr::null_mut());
static PERSONAL: AtomicBool = AtomicBool::new(false);

/// `folder` is the profile below C:, `Users/NAME`.
pub(super) fn use_profile(folder: &str) {
    OWN.store(Box::leak(Box::new(format!("{folder}/{PROFILE}"))), Ordering::Release);
}

/// The place in the profile, for accounts without administrator rights.
fn own() -> Option<&'static str> {
    if super::sequence::privileged() {
        return None;
    }
    // SAFETY: `use_profile` stores a string that is never released or changed.
    unsafe { OWN.load(Ordering::Acquire).as_ref() }.map(|path| path.as_str())
}

/// Whether the product in work belongs to this account alone.
pub(super) fn personal() -> bool {
    PERSONAL.load(Ordering::Acquire)
}

/// The place of the product in work, below drive C and written with `/`.
pub(super) fn current() -> &'static str {
    own().filter(|_| personal()).unwrap_or(MACHINE)
}

/// All places that this account may trust, its own one first.
pub(super) fn all() -> Vec<&'static str> {
    own().into_iter().chain([MACHINE]).collect()
}

pub(super) fn choose(place: &str) {
    PERSONAL.store(own() == Some(place), Ordering::Release);
}

/// A new product belongs to everybody only with ALLUSERS=1. The value 2 leaves
/// the choice to the rights of the account.
pub(super) fn choose_scope(all_users: Option<&str>) {
    PERSONAL.store(own().is_some() && all_users != Some("1"), Ordering::Release);
}
