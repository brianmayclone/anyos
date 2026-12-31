//! Brings the files that earlier versions kept in a folder of their own for
//! Linux, Windows, macOS and Android programs into the one folder of the user.
//!
//! It runs before anybody can sign in, so nothing changes at the same time.
//! What lies at the old place is not done yet. There is no other record, so it
//! goes on after a power failure, and nothing is lost at any point.
//!
//! - Nothing is replaced. A taken name becomes `Name (Linux).txt`.
//! - No link is followed. A link itself moves like a file and keeps its text: the
//!   environment that made it goes on reading it from the old name of the folder.
//! - Rights and owner are set at the old place. The last step is one rename.
//! - What cannot be moved stays where it is and is reported.
#![no_std]
extern crate alloc;

mod android;
mod names;
mod owners;
mod places;
mod profile;
#[cfg(test)]
mod tests;
mod tree;

pub use owners::{Owners, Person};
pub use places::{run, Places};
pub use tree::{Mover, Source};

use alloc::{string::String, vec::Vec};

/// Only for the owner.
pub const MINE: u16 = 0xF00;
/// Others can only go through, 0711.
pub const PASS: u16 = 0xFB00;
/// Files that belong to nobody who has an account, in the home folder of the
/// administrator. MXE uses the same name.
pub const ASIDE: &str = "From other accounts";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    File,
    Folder,
    Link,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found {
    pub kind: Kind,
    pub owner: u16,
    /// A file without content
    pub empty: bool,
    /// Nobody has chosen its rights, and everybody has all.
    pub open: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The new name is in use.
    Taken,
    /// The file has a second name and needs a content of its own first, or it
    /// would have to go to another volume.
    Copy,
    Failed,
}

/// None of these follows a link.
pub trait Files {
    /// `Ok(None)` only if there is certainly nothing.
    fn look(&self, path: &str) -> Result<Option<Found>, ()>;
    /// The names in a folder without `.` and `..`, `None` if one is missing.
    fn list(&self, folder: &str) -> Option<Vec<String>>;
    /// A new folder with this owner and these rights.
    fn make(&self, folder: &str, owner: u16, mode: u16) -> bool;
    fn set_owner(&self, path: &str, owner: u16) -> bool;
    fn set_mode(&self, path: &str, mode: u16) -> bool;
    /// Never replaces anything. If the power failed during an earlier try, both
    /// names can mean one file. Then this removes the old one.
    fn rename(&self, from: &str, to: &str) -> Result<(), Refusal>;
    /// A new file with the same content, rights and owner, safely on the disk.
    fn copy(&self, from: &str, to: &str) -> bool;
    /// A file, a link or an empty folder.
    fn remove(&self, path: &str) -> bool;
    /// A new link.
    fn link(&self, to: &str, path: &str, owner: u16) -> bool;
    /// A small text, `None` if it cannot be read.
    fn read(&self, path: &str) -> Option<String>;
    /// Replaces a small text at once, only for this owner.
    fn write(&self, path: &str, text: &str, owner: u16) -> bool;
    /// The same for a file of the system, which keeps its owner and rights.
    fn replace(&self, path: &str, text: &str) -> bool;
    /// Adds to a text or begins it, safely on the disk when it returns.
    fn append(&self, path: &str, text: &str, owner: u16) -> bool;
}

/// What the user may have to know.
#[derive(Default, Debug)]
pub struct Outcome {
    /// Files, links and whole folders
    pub moved: u32,
    /// Still at the old place. The next start tries it again.
    pub left: Vec<String>,
    /// Folders for the administrator with files of unknown owners
    pub aside: Vec<String>,
}
