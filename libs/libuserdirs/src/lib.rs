//! The folders for the files of a user, and what each environment calls them.
//!
//! They exist once per account, in `/Users/NAME`. Programs for Linux, Windows,
//! macOS and Android use the names that they are used to. Everything that turns
//! such a name into the real one, or back, asks here. Only text: the callers
//! open the files and check the rights of the real place.
//!
//! Paths have to be absolute and normalized. One with `.` or `..` in it is
//! never one of these folders.
#![no_std]
extern crate alloc;

pub mod account_name;
mod place;
#[cfg(test)]
mod tests;

pub use place::{android, former, linux, mac, windows};

use alloc::{format, string::String};

/// The names in `/Users/NAME`, the same in every language.
pub const FOLDERS: [&str; 6] = ["Desktop", "Documents", "Downloads", "Music", "Pictures", "Videos"];

/// Linux programs of an administrator run as this user, see `linux_admin` in
/// the kernel. The six folders of the administrator belong to it.
pub const LINUX_ADMIN: u16 = 59999;

/// The home folder of the administrator. Older versions said `/`.
pub const ROOT_HOME: &str = "/Users/root";

/// Whose folders are meant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    uid: u16,
    home: String,
}

impl Account {
    /// `home` is what the list of accounts says. `None` for accounts that have
    /// no such folders, for example those of services.
    pub fn new(uid: u16, home: &str) -> Option<Self> {
        if uid == 0 || uid == LINUX_ADMIN {
            return Some(Self { uid: 0, home: ROOT_HOME.into() });
        }
        let home = home.trim_end_matches('/');
        let name = home.strip_prefix("/Users/")?;
        let usable = !matches!(name, "" | "." | "..") && !name.contains(['/', '\\', '\0']);
        // Nobody else gets into the folders of the administrator or of all.
        let taken = ["root", "Shared"].iter().any(|other| name.eq_ignore_ascii_case(other));
        (usable && !taken).then(|| Self { uid, home: home.into() })
    }

    pub fn uid(&self) -> u16 {
        self.uid
    }

    /// `/Users/NAME`
    pub fn home(&self) -> &str {
        &self.home
    }

    /// NAME, which is also the name of the folder in `C:\Users`.
    pub fn name(&self) -> &str {
        &self.home["/Users/".len()..]
    }

    /// The home folder for Linux programs, as they name it.
    pub fn linux_home(&self) -> String {
        format!("/home/lxe-{}", self.uid)
    }

    /// The home folder for the variable `HOME`. Accounts of services have none.
    pub fn home_of(uid: u16, stored: &str) -> &str {
        if uid == 0 && matches!(stored, "" | "/") { ROOT_HOME } else { stored }
    }

    /// Who the six folders belong to.
    pub fn owner(&self) -> u16 {
        if self.uid == 0 { LINUX_ADMIN } else { self.uid }
    }
}
