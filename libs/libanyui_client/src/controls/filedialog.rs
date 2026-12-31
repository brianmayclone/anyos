use crate::lib;
use alloc::string::String;
use alloc::vec::Vec;

pub struct FileDialog;

/// Wishes for a file dialog. `owner` is a window of this program or 0.
#[derive(Default)]
pub struct FilePanel<'a> {
    pub owner: u32,
    pub files: bool,
    pub folders: bool,
    pub many: bool,
    pub save: bool,
    pub hidden: bool,
    /// Applications count as one file.
    pub packages: bool,
    pub folder: &'a str,
    pub name: &'a str,
    pub title: &'a str,
    /// Label of the button.
    pub action: &'a str,
    /// Extensions without the dot, separated by commas.
    pub kinds: &'a str,
    /// For Windows programs: the folder that is drive C, so that the user can
    /// type `C:\folder\name`.
    pub drive: &'a str,
    /// File types to choose from, instead of `kinds`: a label and extensions
    /// separated by commas, none of them for "All files".
    pub types: &'a [(&'a str, &'a str)],
    /// The type to begin with, from 1.
    pub first_type: usize,
    /// A name without an extension gets that of the chosen type.
    pub complete: bool,
}

impl FilePanel<'_> {
    /// Waits for the user. No paths after "Cancel".
    pub fn run(&self) -> Vec<String> {
        self.run_with_type().0
    }

    /// Like `run`, with the number of the file type that the user chose. It is
    /// 0 without `types`.
    pub fn run_with_type(&self) -> (Vec<String>, usize) {
        let Some(show) = lib().file_panel else {
            // An older anyUI knows one file or one folder.
            let path = match (self.save, self.files) {
                (true, _) => FileDialog::file_with_title(self.title, Some(self.name)),
                (_, true) => FileDialog::file_with_title(self.title, None),
                _ => FileDialog::open_folder(),
            };
            return (path.into_iter().collect(), 0);
        };
        let flags = [self.files, self.folders, self.many, self.save, self.hidden, self.packages, self.complete];
        let flags = flags.iter().enumerate().fold(0, |all, (bit, on)| all | (*on as u32) << bit);
        let mut wishes = alloc::format!(
            "{}\x1F{}\x1F{}\x1F{}\x1F{}\x1F{}\x1F{}\x1F",
            flags, self.folder, self.name, self.title, self.action, self.kinds, self.drive
        );
        for (label, extensions) in self.types {
            wishes.extend([*label, "\x1D", *extensions, "\x1E"]);
        }
        wishes.push_str(&alloc::format!("\x1F{}", self.first_type));
        let mut buf = alloc::vec![0; if self.many { 1 << 18 } else { 1024 }];
        let n = show(self.owner, wishes.as_ptr(), wishes.len() as u32, buf.as_mut_ptr(), buf.len() as u32) as usize;
        // Rather nothing than a part of what was chosen.
        let text = buf.get(..n).and_then(|b| core::str::from_utf8(b).ok()).unwrap_or("");
        let (paths, chosen) = text.split_once('\x1F').unwrap_or((text, ""));
        (paths.split('\x1E').filter(|p| !p.is_empty()).map(String::from).collect(), chosen.parse().unwrap_or(0))
    }

    /// Closes the dialog that is open, for example from a timer.
    pub fn cancel() {
        if let Some(cancel) = lib().file_panel_cancel {
            cancel();
        }
    }
}

/// Room for the longest path of anyOS and a NUL.
const PATH_SIZE: usize = 1024;

impl FileDialog {
    /// Show an Open Folder dialog. Returns `Some(path)` or `None` if cancelled.
    pub fn open_folder() -> Option<String> {
        let mut buf = [0u8; PATH_SIZE];
        let len = (lib().open_folder_fn)(buf.as_mut_ptr(), buf.len() as u32);
        if len == 0 {
            return None;
        }
        let s = core::str::from_utf8(&buf[..len as usize]).unwrap_or("");
        Some(String::from(s))
    }

    /// Show an Open File dialog. Returns `Some(path)` or `None` if cancelled.
    pub fn open_file() -> Option<String> {
        let mut buf = [0u8; PATH_SIZE];
        let len = (lib().open_file_fn)(buf.as_mut_ptr(), buf.len() as u32);
        if len == 0 {
            return None;
        }
        let s = core::str::from_utf8(&buf[..len as usize]).unwrap_or("");
        Some(String::from(s))
    }

    /// Show a Save File dialog. Returns `Some(path)` or `None` if cancelled.
    pub fn save_file(default_name: &str) -> Option<String> {
        let mut buf = [0u8; PATH_SIZE];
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
        let mut buf = [0u8; PATH_SIZE];
        let n = show(buf.as_mut_ptr(), buf.len() as u32, ptr, len, title.as_ptr(), title.len() as u32);
        if n == 0 { return None; }
        core::str::from_utf8(buf.get(..n as usize)?).ok().map(String::from)
    }

    /// Show a Create Folder dialog. Returns `Some(path)` of created folder or `None` if cancelled.
    pub fn create_folder() -> Option<String> {
        let mut buf = [0u8; PATH_SIZE];
        let len = (lib().create_folder_fn)(buf.as_mut_ptr(), buf.len() as u32);
        if len == 0 {
            return None;
        }
        let s = core::str::from_utf8(&buf[..len as usize]).unwrap_or("");
        Some(String::from(s))
    }
}
