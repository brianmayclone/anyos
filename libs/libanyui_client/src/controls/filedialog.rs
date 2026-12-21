use crate::lib;
use alloc::string::String;

pub struct FileDialog;

impl FileDialog {
    /// Show an Open Folder dialog. Returns `Some(path)` or `None` if cancelled.
    pub fn open_folder() -> Option<String> {
        let mut buf = [0u8; 257];
        let len = (lib().open_folder_fn)(buf.as_mut_ptr(), buf.len() as u32);
        if len == 0 {
            return None;
        }
        let s = core::str::from_utf8(&buf[..len as usize]).unwrap_or("");
        Some(String::from(s))
    }

    /// Show an Open File dialog. Returns `Some(path)` or `None` if cancelled.
    pub fn open_file() -> Option<String> {
        let mut buf = [0u8; 257];
        let len = (lib().open_file_fn)(buf.as_mut_ptr(), buf.len() as u32);
        if len == 0 {
            return None;
        }
        let s = core::str::from_utf8(&buf[..len as usize]).unwrap_or("");
        Some(String::from(s))
    }

    /// Show a Save File dialog. Returns `Some(path)` or `None` if cancelled.
    pub fn save_file(default_name: &str) -> Option<String> {
        let mut buf = [0u8; 257];
        let len = (lib().save_file_fn)(
            buf.as_mut_ptr(),
            buf.len() as u32,
            default_name.as_ptr(),
            default_name.len() as u32,
        );
        if len == 0 {
            return None;
        }
        let s = core::str::from_utf8(&buf[..len as usize]).unwrap_or("");
        Some(String::from(s))
    }

    /// Open with None or save with Some(default_name). Older anyUI runtimes
    /// retain the standard title and the same selection behavior.
    pub fn file_with_title(title: &str, default_name: Option<&str>) -> Option<String> {
        let Some(show) = lib().file_with_title_fn.filter(|_| !title.is_empty()) else {
            return match default_name {
                Some(name) => Self::save_file(name),
                None => Self::open_file(),
            };
        };
        let (ptr, len) = default_name
            .map(|s| (s.as_ptr(), s.len() as u32))
            .unwrap_or((core::ptr::null(), 0));
        let mut buf = [0u8; 257];
        let n = show(buf.as_mut_ptr(), buf.len() as u32, ptr, len, title.as_ptr(), title.len() as u32);
        if n == 0 { return None; }
        core::str::from_utf8(buf.get(..n as usize)?).ok().map(String::from)
    }

    /// Show a Create Folder dialog. Returns `Some(path)` of created folder or `None` if cancelled.
    pub fn create_folder() -> Option<String> {
        let mut buf = [0u8; 257];
        let len = (lib().create_folder_fn)(buf.as_mut_ptr(), buf.len() as u32);
        if len == 0 {
            return None;
        }
        let s = core::str::from_utf8(&buf[..len as usize]).unwrap_or("");
        Some(String::from(s))
    }
}
