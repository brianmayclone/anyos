//! What is known when a program ends by a fault. It goes to the terminal, and to
//! a file that `mxe` names in `MXE_REPORT` and shows to the user.

use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::PathBuf;
use std::sync::OnceLock;

/// Several threads or helpers may report. More than this helps nobody.
const MOST: u64 = 256 << 10;

static FILE: OnceLock<PathBuf> = OnceLock::new();

/// Before a signal can arrive, as reading the environment is not safe there.
pub fn init() {
    if let Some(path) = std::env::var_os("MXE_REPORT").filter(|p| !p.is_empty()) {
        let _ = FILE.set(path.into());
    }
}

/// For the file only.
pub fn note(text: &str) {
    let Some(path) = FILE.get() else { return };
    if let Some(folder) = path.parent() {
        let _ = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(folder);
    }
    let file = std::fs::OpenOptions::new().append(true).create(true).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(path);
    if let Ok(mut file) = file {
        if file.metadata().is_ok_and(|m| m.len() < MOST) {
            let _ = file.write_all(text.as_bytes());
        }
    }
}

/// For the terminal and the file. In one piece, as several threads may report at once.
pub fn tell(text: &str) {
    eprint!("{text}");
    note(text);
}
