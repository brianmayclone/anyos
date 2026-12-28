//! The name others see. The name somebody signs in to the computer with is
//! often a real one, and strangers on a server need not know it.

use alloc::format;
use alloc::string::String;

/// The name to begin with, as long as nobody has chosen one. Whoever has been
/// on servers before is known there by the sign-in name, with everything they
/// own, and keeps it. All others get a neutral one with a number.
pub fn first(been: bool, login: &str, word: &str, dice: u32) -> String {
    let login = login.trim();
    if been && !login.is_empty() {
        return String::from(login);
    }
    format!("{} {}", word, 1000 + dice % 9000)
}
