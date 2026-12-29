//! The files that WXE itself puts on drive C.
//!
//! The start of the system compares all of them with the content in this
//! program, more than 20 MB. It then remembers their sizes and times, and the
//! start of a Windows program only looks at those. After any difference the
//! content counts again. This holds only where nobody can change a file and
//! its time without the permission to maintain Windows programs.
use crate::config::WxeConfig;
use crate::rootfs::{join, path_exists};
use alloc::{format, string::String, vec::Vec};
use anyos_std::fs;

/// A file on drive C and what has to be in it.
pub(crate) type Expected = (String, &'static [u8]);

/// A file that changes again so soon could keep its time.
const SETTLED_SECONDS: i64 = 4;

fn record_path(config: &WxeConfig) -> String {
    join(&config.db, "runtime-files")
}

/// Size and time of every file, for this build of WXE. Also the time of the
/// youngest one. None if a file is missing.
fn describe(files: &[Expected]) -> Option<(String, i64)> {
    let mut text = format!("{}\n", env!("WXE_RUNTIME_FILES"));
    let mut youngest = 0;
    for (path, _) in files {
        let mut st = [0; 7];
        if fs::lstat(path, &mut st) != 0 || st[0] != 0 {
            return None;
        }
        youngest = youngest.max(i64::from(st[6]));
        text.push_str(&format!("{} {} {}\n", st[1], st[6], path));
    }
    Some((text, youngest))
}

fn matches((path, content): &Expected) -> bool {
    if let Some(image) = path.rsplit('/').next().and_then(crate::rootfs::xinput_image) {
        return crate::rootfs::xinput_ready(path, image) == Some(true);
    }
    fs::read_to_vec(path).is_ok_and(|bytes| bytes == *content)
}

/// Compare the content of all files and remember the result.
pub(crate) fn verify(config: &WxeConfig, files: &[Expected]) -> bool {
    let before = describe(files);
    if !files.iter().all(matches) {
        return false;
    }
    if let Some((text, youngest)) = before {
        let same = describe(files).is_some_and(|after| after.0 == text);
        if same && youngest + SETTLED_SECONDS < anyos_std::timezone::now_utc() && !recorded(config, &text) {
            // Without the record the next program compares the content again.
            let _ = fs::write_bytes(&record_path(config), text.as_bytes());
        }
    }
    true
}

fn recorded(config: &WxeConfig, text: &str) -> bool {
    let path = record_path(config);
    path_exists(&path) && fs::read_to_vec(&path).is_ok_and(|known: Vec<u8>| known == text.as_bytes())
}

/// The kernel keeps other programs out of these folders of the shared drive and
/// of the database, see `classify` in `fs/vfs/protected.rs`.
fn protected(config: &WxeConfig, path: &str) -> bool {
    ["Windows/System32/", "Windows/SysWOW64/"].iter().any(|folder| path.starts_with(&join(&config.drive_c, folder)))
}

/// Nothing has changed since `verify`.
pub(crate) fn unchanged(config: &WxeConfig, files: &[Expected]) -> bool {
    config.is_stock()
        && describe(files).is_some_and(|(text, _)| recorded(config, &text))
        && files.iter().filter(|(path, _)| !protected(config, path)).all(matches)
}
