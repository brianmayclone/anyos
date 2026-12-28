// SPDX-License-Identifier: MIT
//! Moves the records of an app to the folder of its new identifier.
//!
//! The power can fail after every step. Until all records lie in a folder of
//! their own, nothing counts and nothing is removed. Then that folder gets its
//! name at once. A mark in it says that the old records are still there.
use alloc::{format, string::String, vec::Vec};

/// Neither can be the name of a record or of an app.
const PART: &str = ".new";
const MARK: &str = ".former";

/// What this needs from the disk. `None` and `false` stand for an error.
pub trait Folders {
    fn there(&mut self, path: &str) -> Option<bool>;
    /// The names of the records in a folder
    fn records(&mut self, folder: &str) -> Option<Vec<String>>;
    fn make(&mut self, folder: &str) -> bool;
    /// `Some(false)` if the record is damaged and stays where it is.
    fn copy(&mut self, from: &str, to: &str, record: &str) -> Option<bool>;
    fn mark(&mut self, file: &str) -> bool;
    /// After this the new name is on the disk.
    fn rename(&mut self, from: &str, to: &str) -> bool;
    fn remove(&mut self, path: &str) -> bool;
    fn remove_folder(&mut self, folder: &str) -> bool;
}

/// `only_one` tells whether no other app can own the old records. If there is
/// one, nothing moves, now or later: nobody can tell whose they are, and the
/// user enters the password again. False means that the disk gave an error: the app must
/// not write anything yet, or its older records would never follow.
pub fn take_over(disk: &mut impl Folders, from: &str, to: &str, only_one: impl FnOnce() -> Option<bool>) -> bool {
    match disk.there(to) {
        None => return false,
        Some(true) => {
            finish(disk, from, to);
            return true;
        }
        Some(false) => {}
    }
    match disk.there(from) {
        None => return false,
        Some(false) => return true,
        Some(true) => {}
    }
    match only_one() {
        None => return false,
        // The empty folder keeps this answer, also if the other app is removed.
        Some(false) => return disk.make(to),
        Some(true) => {}
    }
    let part = format!("{to}{PART}");
    let ready = match disk.there(&part) {
        None => false,
        Some(true) => disk.remove_folder(&part) && disk.make(&part),
        Some(false) => disk.make(&part),
    };
    if !ready {
        return false;
    }
    let Some(moved) = copy_all(disk, from, &part) else {
        disk.remove_folder(&part);
        return false;
    };
    if !moved {
        disk.remove_folder(&part);
        return true;
    }
    if !disk.mark(&format!("{part}/{MARK}")) || !disk.rename(&part, to) {
        disk.remove_folder(&part);
        return false;
    }
    finish(disk, from, to);
    true
}

/// Whether there was anything to copy.
fn copy_all(disk: &mut impl Folders, from: &str, part: &str) -> Option<bool> {
    let mut any = false;
    for record in disk.records(from)? {
        any |= disk.copy(from, part, &record)?;
    }
    Some(any)
}

/// The new folder is complete. What fails here is done with the next request.
fn finish(disk: &mut impl Folders, from: &str, to: &str) {
    let mark = format!("{to}/{MARK}");
    if disk.there(&mark) != Some(true) {
        return;
    }
    let (Some(old), Some(new)) = (disk.records(from), disk.records(to)) else { return };
    for record in old.iter().filter(|record| new.contains(record)) {
        if !disk.remove(&format!("{from}/{record}")) {
            return;
        }
    }
    disk.remove(&mark);
}
