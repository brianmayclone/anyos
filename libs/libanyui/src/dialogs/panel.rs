//! What a program asks of a file dialog beyond a single file or folder.

use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::fs::DirEntry;

const FILES: u32 = 1;
const FOLDERS: u32 = 2;
const MANY: u32 = 4;
const SAVE: u32 = 8;
const HIDDEN: u32 = 16;
const PACKAGES: u32 = 32;

/// Fields of the text a program sends, separated by 0x1F: flags, folder to
/// begin in, file name, title, label of the button, extensions with commas,
/// the folder that the program calls drive C.
#[derive(Default)]
pub(crate) struct Panel {
    pub flags: u32,
    pub folder: String,
    pub name: String,
    pub title: String,
    pub action: String,
    pub kinds: Vec<String>,
    pub drive: String,
    /// The user has seen that this file exists.
    pub replace: String,
    pub found: Vec<String>,
}

impl Panel {
    pub fn parse(text: &str) -> Option<Self> {
        let mut fields = text.split('\x1F');
        let flags = fields.next()?.parse().ok()?;
        let mut next = || String::from(fields.next().unwrap_or(""));
        let mut panel = Self { flags, folder: next(), name: next(), title: next(), action: next(), ..Self::default() };
        panel.kinds = next().split(',').filter(|k| !k.is_empty()).map(String::from).collect();
        panel.drive = next();
        Some(panel)
    }

    fn has(&self, flag: u32) -> bool {
        self.flags & flag != 0
    }

    pub fn saves(&self) -> bool {
        self.has(SAVE)
    }

    pub fn folders(&self) -> bool {
        self.has(FOLDERS)
    }

    pub fn files(&self) -> bool {
        self.has(FILES)
    }

    pub fn many(&self) -> bool {
        self.has(MANY)
    }

    fn matches(&self, name: &str) -> bool {
        self.kinds.is_empty()
            || self.kinds.iter().any(|kind| {
                let (n, k) = (name.as_bytes(), kind.as_bytes());
                n.len() > k.len() && n[n.len() - k.len() - 1] == b'.' && n[n.len() - k.len()..].eq_ignore_ascii_case(k)
            })
    }

    /// Applications are folders, but most programs treat them as one file.
    pub fn is_package(&self, name: &str) -> bool {
        self.has(PACKAGES) && name.len() > 4 && name.ends_with(".app")
    }

    pub fn shows(&self, name: &str, folder: bool) -> bool {
        (self.has(HIDDEN) || !name.starts_with('.')) && (folder && !self.is_package(name) || self.matches(name))
    }

    /// Can this entry be the answer?
    pub fn takes(&self, entry: &DirEntry) -> bool {
        if entry.is_dir() && !self.is_package(&entry.name) {
            self.folders()
        } else {
            self.files() && self.matches(&entry.name)
        }
    }

    /// The name with an extension that the program can write.
    pub fn complete(&self, name: &str) -> String {
        let mut name = String::from(name);
        if !self.matches(&name) {
            name.push('.');
            name.push_str(&self.kinds[0]);
        }
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_extensions() {
        let p = Panel::parse("33\x1F/a\x1Fb\x1F\x1FTake\x1Fpng,tar.gz").unwrap();
        assert!(p.files() && !p.folders() && !p.many() && !p.saves());
        assert_eq!((&*p.folder, &*p.name, &*p.title, &*p.action), ("/a", "b", "", "Take"));
        assert!(p.shows("x.PNG", false) && p.shows("x.tar.gz", false) && p.shows("x", true));
        assert!(!p.shows("png", false) && !p.shows(".png", false) && !p.shows("ä", false) && !p.shows(".x", true));
        assert!(!p.shows("A.app", true));
        assert_eq!((&*p.complete("x"), &*p.complete("x.png")), ("x.png", "x.png"));
        let p = Panel::parse("1").unwrap();
        assert!(p.shows("x", false) && p.complete("x") == "x" && !p.is_package("A.app"));
        assert!(p.drive.is_empty() && Panel::parse("9\x1F\x1F\x1F\x1F\x1F\x1F/w").unwrap().drive == "/w");
        assert!(Panel::parse("").is_none());
    }
}
