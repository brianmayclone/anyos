//! What a program asks of a file dialog beyond a single file or folder.

use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::fs::DirEntry;
use anyos_std::user_dirs::{windows::{self, Place}, Account};

use super::types::Types;

const FILES: u32 = 1;
const FOLDERS: u32 = 2;
const MANY: u32 = 4;
const SAVE: u32 = 8;
const HIDDEN: u32 = 16;
const PACKAGES: u32 = 32;
const COMPLETE: u32 = 64;

/// Fields of the text a program sends, separated by 0x1F: flags, folder to
/// begin in, file name, title, label of the button, extensions with commas,
/// the folder that the program calls drive C, file types to choose from (see
/// `Types`, they count instead of the extensions), the number of the first one.
#[derive(Default)]
pub(crate) struct Panel {
    pub flags: u32,
    pub folder: String,
    pub name: String,
    pub title: String,
    pub action: String,
    pub kinds: Vec<String>,
    pub drive: String,
    pub types: Types,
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
        panel.types = Types::parse(&next(), &next());
        Some(panel)
    }

    /// The folder to show for `path`. The program sees the folders of the user
    /// on its drive C, where only empty ones with the same names stand for them.
    pub fn place(&self, path: &str, account: Option<&Account>) -> Option<String> {
        let rest = path.strip_prefix(self.drive.as_str()).filter(|rest| !self.drive.is_empty() && rest.starts_with('/'))?;
        match windows::real(rest, account?)? {
            Place::Real(place) => Some(place),
            Place::Drive(_) => None,
        }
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
        if let Some(chosen) = self.types.current() {
            return chosen.matches(name);
        }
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
        if self.types.current().is_some() {
            return if self.has(COMPLETE) { self.types.complete(name) } else { name.into() };
        }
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
    fn folders_of_the_user_on_drive_c() {
        let p = Panel::parse("1\x1F\x1F\x1F\x1F\x1F\x1F/w").unwrap();
        let anna = Account::new(1000, "/Users/anna");
        let place = |path| p.place(path, anna.as_ref());
        assert_eq!(place("/w/Users/anna/Documents/a").as_deref(), Some("/Users/anna/Documents/a"));
        for same in ["/w", "/w/Users/anna", "/w/Users/anna/AppData", "/w/Users/root/Documents", "/ww/Users/anna/Documents", "/Users/anna/Documents"] {
            assert_eq!(place(same), None, "{same}");
        }
        assert_eq!(p.place("/w/Users/anna/Documents", None), None);
        assert_eq!(Panel::parse("1").unwrap().place("/Users/anna/Documents", anna.as_ref()), None);
    }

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
        let typed = |flags| Panel::parse(&[flags, "\x1F\x1F\x1F\x1F\x1F\x1F\x1FA\x1Da\x1EB\x1Db\x1F2"].concat()).unwrap();
        let p = typed("73");
        assert!(p.shows("x.b", false) && !p.shows("x.a", false) && p.shows("x", true));
        assert_eq!((&*p.complete("x"), &*p.complete("x.a"), &*typed("9").complete("x")), ("x.b", "x.a", "x"));
    }
}
