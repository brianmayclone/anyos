//! From the names of an environment to the real ones and back.
use crate::{Account, FOLDERS};
use alloc::{format, string::String};

/// A name in an environment and the folder in `/Users/NAME` behind it. On the
/// way back the first match counts, so the longer one comes first.
type Names = &'static [(&'static str, &'static str)];

const SAME: Names = &[
    ("Desktop", "Desktop"),
    ("Documents", "Documents"),
    ("Downloads", "Downloads"),
    ("Music", "Music"),
    ("Pictures", "Pictures"),
    ("Videos", "Videos"),
];
const MAC: Names = &[("Movies", "Videos")];
const ANDROID: Names = &[
    ("DCIM", "Pictures/DCIM"),
    ("Documents", "Documents"),
    ("Download", "Downloads"),
    ("Movies", "Videos"),
    ("Music", "Music"),
    ("Pictures", "Pictures"),
];

/// What follows `folder` in `path`: nothing, or `/` and more.
fn below<'a>(path: &'a str, folder: &str, any_case: bool) -> Option<&'a str> {
    let (start, rest) = (path.get(..folder.len())?, path.get(folder.len()..)?);
    let same = if any_case { start.eq_ignore_ascii_case(folder) } else { start == folder };
    (same && (rest.is_empty() || rest.starts_with('/'))).then_some(rest)
}

fn normal(path: &str) -> bool {
    path.starts_with('/') && !path.split('/').any(|part| matches!(part, "." | ".."))
}

/// `rest` is what follows a home folder.
fn change(rest: &str, any_case: bool, mut names: impl Iterator<Item = (&'static str, &'static str)>) -> Option<String> {
    let rest = rest.strip_prefix('/')?;
    names.find_map(|(from, to)| below(rest, from, any_case).map(|tail| format!("{to}{tail}")))
}

fn there(names: Names) -> impl Iterator<Item = (&'static str, &'static str)> {
    names.iter().copied()
}

fn back(names: Names) -> impl Iterator<Item = (&'static str, &'static str)> {
    names.iter().map(|&(shown, real)| (real, shown))
}

/// The administrator had these folders directly in `/` before. Programs and
/// documents still name them, but nothing is to be seen there any more.
pub fn former(path: &str) -> Option<String> {
    if !normal(path) {
        return None;
    }
    Some(format!("{}/{}", crate::ROOT_HOME, change(path, true, there(SAME))?))
}

/// Linux programs: `/home/lxe-UID/Downloads`. Capital letters matter there.
pub mod linux {
    use super::*;

    /// The real path if `path` is in one of the six folders.
    pub fn real(path: &str, account: &Account) -> Option<String> {
        let rest = below(path, &account.linux_home(), false).filter(|_| normal(path))?;
        Some(format!("{}/{}", account.home(), change(rest, false, there(SAME))?))
    }

    /// The one name that a real path has for Linux programs. It is always the
    /// one in their home folder, however the file was opened.
    pub fn shown(path: &str, account: &Account) -> Option<String> {
        let rest = below(path, account.home(), true).filter(|_| normal(path))?;
        Some(format!("{}/{}", account.linux_home(), change(rest, true, back(SAME))?))
    }

    /// Whether this is one of the six folders itself. Its name cannot be
    /// removed or changed.
    pub fn fixed(path: &str, account: &Account) -> bool {
        below(path, &account.linux_home(), false).and_then(|rest| rest.strip_prefix('/')).is_some_and(|name| FOLDERS.contains(&name))
    }

    /// The content of `~/.config/user-dirs.dirs`.
    pub fn user_dirs() -> String {
        let mut text = String::from("# Written by anyOS. These are the folders of the account.\n");
        for (key, name) in [
            ("DESKTOP", "Desktop"), ("DOCUMENTS", "Documents"), ("DOWNLOAD", "Downloads"),
            ("MUSIC", "Music"), ("PICTURES", "Pictures"), ("VIDEOS", "Videos"),
        ] {
            text.push_str(&format!("XDG_{key}_DIR=\"$HOME/{name}\"\n"));
        }
        text
    }
}

/// Windows programs: `C:\Users\NAME\Downloads`. Paths on drive C are given
/// here with `/` and without `C:`.
pub mod windows {
    use super::*;

    /// The one profile that all accounts shared before.
    pub const FORMER: &str = "/Users/Default";

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Place {
        /// One of the six folders: a path of anyOS
        Real(String),
        /// The rest of the profile, such as `AppData`: a path on drive C
        Drive(String),
    }

    /// Where a path in the profile of the account leads. The former profile
    /// is another name for it. `None` for everything else on the drive.
    pub fn real(path: &str, account: &Account) -> Option<Place> {
        if !normal(path) {
            return None;
        }
        let rest = below(path, account.home(), true).or_else(|| below(path, FORMER, true))?;
        Some(match change(rest, true, there(SAME)) {
            Some(place) => Place::Real(format!("{}/{place}", account.home())),
            None => Place::Drive(format!("{}{rest}", account.home())),
        })
    }

    /// What is neither on drive C nor in the six folders appears below this
    /// folder of the drive: `C:\anyOS\Volumes\STICK`. It exists only as a name.
    pub const OUTSIDE: &str = "/anyOS";

    /// The real path behind a name below [`OUTSIDE`].
    pub fn outside(path: &str) -> Option<&str> {
        let rest = below(path, OUTSIDE, true).filter(|_| normal(path))?;
        Some(if rest.is_empty() { "/" } else { rest })
    }

    /// The one name on drive C of a real path that is not on this drive.
    pub fn named(path: &str, account: Option<&Account>) -> String {
        account.and_then(|account| shown(path, account))
            .unwrap_or_else(|| format!("{OUTSIDE}{}", path.trim_end_matches('/')))
    }

    /// The path on drive C of a real path in the six folders. Everything else
    /// in `/Users/NAME` is outside: `C:\Users\NAME` is the profile.
    pub fn shown(path: &str, account: &Account) -> Option<String> {
        let rest = below(path, account.home(), true).filter(|_| normal(path))?;
        Some(format!("{}/{}", account.home(), change(rest, true, back(SAME))?))
    }
}

/// macOS programs live in `/Users/NAME` already. They learn the name `Videos`
/// for the folder of films, only a built-in `~/Movies` has to be changed.
pub mod mac {
    use super::*;

    pub fn real(path: &str, account: &Account) -> Option<String> {
        let rest = below(path, account.home(), true).filter(|_| normal(path))?;
        Some(format!("{}/{}", account.home(), change(rest, true, there(MAC))?))
    }
}

/// Android apps: `/sdcard/Download`. This says where something is, not whether
/// an app may see it.
pub mod android {
    use super::*;

    const ROOTS: [&str; 4] = ["/sdcard", "/storage/emulated/0", "/storage/self/primary", "/data/media/0"];

    pub fn real(path: &str, account: &Account) -> Option<String> {
        let rest = ROOTS.iter().find_map(|root| below(path, root, false)).filter(|_| normal(path))?;
        Some(format!("{}/{}", account.home(), change(rest, true, there(ANDROID))?))
    }

    /// `Pictures/DCIM` has only the name `DCIM`, so that nothing appears twice.
    pub fn shown(path: &str, account: &Account) -> Option<String> {
        let rest = below(path, account.home(), true).filter(|_| normal(path))?;
        Some(format!("/storage/emulated/0/{}", change(rest, true, back(ANDROID))?))
    }
}
