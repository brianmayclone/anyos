//! Which folders belong to a user and where their index is.

use alloc::{format, string::String};

/// The account of the system has the whole drive as its home. Only these
/// folders of it are its own files.
const OWN_FOLDERS: [&str; 8] =
    ["Desktop", "Documents", "Downloads", "Movies", "Music", "Pictures", "Public", "Videos"];
/// Made by programs and full of files that nobody looks for.
const MACHINE_FOLDERS: [&str; 6] = ["node_modules", "__pycache__", "AppData", "drive_c", "target", "lost+found"];
/// A folder with one of these files is left out.
pub const LEAVE_OUT: [&str; 2] = [".noindex", "CACHEDIR.TAG"];

/// Private folder with the index of the user with this home.
pub fn folder(home: &str) -> String {
    format!("{}/.search", home.trim_end_matches('/'))
}

/// Number of an index file. The largest one counts.
pub fn generation(name: &str) -> Option<u32> {
    let digits = name.strip_prefix("index-")?;
    digits.bytes().all(|b| b.is_ascii_digit()).then(|| digits.parse().ok()).flatten()
}

pub fn join(folder: &str, name: &str) -> String {
    format!("{}/{}", folder.trim_end_matches('/'), name)
}

/// Whether the walk goes into a folder or takes a file. `folder` is where the
/// entry is.
pub fn belongs(home: &str, folder: &str, name: &str, is_folder: bool) -> bool {
    if name.is_empty() || name.starts_with('.') || name.contains(['/', '\n', '\0']) {
        return false;
    }
    let top = home.trim_end_matches('/').is_empty() && folder.trim_end_matches('/').is_empty();
    if top && !(is_folder && OWN_FOLDERS.contains(&name)) {
        return false;
    }
    !is_folder || !MACHINE_FOLDERS.contains(&name)
}

/// Programs count as one thing, not as a folder.
pub fn is_bundle(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".app")
}
