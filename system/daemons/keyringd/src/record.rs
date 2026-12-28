//! Sealed files, and the key that seals them.
//!
//! A record that is there but cannot be read is not a missing one. Who takes
//! it for that writes a new one over it, and what was in it is lost.
use crate::hex;
use alloc::{format, string::String, vec::Vec};
use anyos_std::{error::Error, fs::{self, Write}};
use libtls::crypto::{chacha20poly1305, sha256::Sha256};

const VERSION: u8 = 1;
const HEAD: usize = 1 + 12 + 16;
/// Every file is written under this name first. Names of records are digits,
/// so none can be the same.
const PART: &str = ".new";
/// How many damaged files of one name are kept.
const KEPT: usize = 9;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failed {
    Missing,
    /// The disk gave an error. It may work again later.
    Unreadable,
    /// The file could be read, but its content is not what was written.
    Damaged,
}

impl Failed {
    pub fn answer(self) -> &'static str {
        match self {
            Failed::Missing => "ERR\tnot_found",
            Failed::Unreadable => "ERR\tio",
            Failed::Damaged => "ERR\tdamaged",
        }
    }
}

fn read(path: &str) -> Result<Vec<u8>, Failed> {
    // A folder reads like an empty file. Nobody wrote it here, so it stays.
    let mut stat = [0; 7];
    if fs::lstat_result(path, &mut stat).is_ok() && stat[0] == 1 {
        return Err(Failed::Unreadable);
    }
    fs::read_to_vec(path).map_err(|error| match error {
        Error::NotFound => Failed::Missing,
        _ => Failed::Unreadable,
    })
}

pub fn load(path: &str, key: &[u8; 32], aad: &[u8]) -> Result<Vec<u8>, Failed> {
    let record = read(path)?;
    if record.len() < HEAD || record[0] != VERSION {
        return Err(Failed::Damaged);
    }
    let nonce = record[1..13].try_into().unwrap();
    let tag = record[13..HEAD].try_into().unwrap();
    let mut body = record[HEAD..].to_vec();
    if chacha20poly1305::decrypt(key, &nonce, aad, &mut body, &tag) { Ok(body) } else { Err(Failed::Damaged) }
}

/// Writes a record. A damaged one in its place is kept under another name, and
/// one that the disk does not give now stays where it is.
pub fn store(path: &str, key: &[u8; 32], aad: &[u8], secret: &[u8]) -> bool {
    match load(path, key, aad) {
        Err(Failed::Unreadable) => return false,
        Err(Failed::Damaged) if !set_aside(path) => return false,
        _ => {}
    }
    let mut nonce = [0u8; 12];
    if !anyos_std::sys::random_strong(&mut nonce) {
        return false;
    }
    let (mut body, mut tag) = (secret.to_vec(), [0u8; 16]);
    chacha20poly1305::encrypt(key, &nonce, aad, &mut body, &mut tag);
    write(path, &[&[VERSION][..], &nonce, &tag, &body].concat())
}

/// Puts a complete file in the place of the old one. Without power in between,
/// the old one is still there.
fn write(path: &str, data: &[u8]) -> bool {
    let part = format!("{}/{PART}", folder(path));
    let written = fs::File::create(&part).is_ok_and(|mut file| {
        file.write_all(data).is_ok() && fs::fsync(file.fd() as i32) && file.finish().is_ok()
    });
    let done = written
        && fs::chmod_unix(&part, 0o600) == 0
        && read(&part).as_deref() == Ok(data)
        && fs::rename(&part, path) == 0;
    if !done {
        fs::unlink(&part);
    }
    done
}

fn folder(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// Where damaged files of this name are kept. Names of records can be as long
/// as a file name may be, so this is a short one.
fn aside(path: &str) -> impl Iterator<Item = String> + '_ {
    let mut hash = Sha256::new();
    hash.update(path.as_bytes());
    let name = hex(&hash.finalize()[..16]);
    (1..=KEPT).map(move |n| format!("{}/.damaged-{name}-{n}", folder(path)))
}

fn set_aside(path: &str) -> bool {
    let free = |to: &String| fs::lstat_result(to, &mut [0; 7]) == Err(Error::NotFound);
    let to = aside(path).find(free).or_else(|| aside(path).last());
    to.is_some_and(|to| {
        anyos_std::println!("keyringd: {} is damaged, kept as {}", path, to);
        fs::rename(path, &to) == 0
    })
}

fn gone(path: &str) -> bool {
    fs::unlink(path) == 0 || fs::lstat_result(path, &mut [0; 7]) == Err(Error::NotFound)
}

/// True if there is no such record afterwards. Damaged ones of this name go as
/// well: most of a password could still be read from them.
pub fn remove(path: &str) -> bool {
    aside(path).fold(gone(path), |all, kept| gone(&kept) && all)
}

/// The disk for `take_over`: records of one app become records of another.
pub struct Move<'a> {
    pub key: &'a [u8; 32],
    /// What is sealed with every record of the old and of the new app
    pub old: &'a str,
    pub new: &'a str,
}

impl crate::take_over::Folders for Move<'_> {
    fn there(&mut self, path: &str) -> Option<bool> {
        match fs::lstat_result(path, &mut [0; 7]) {
            Ok(_) => Some(true),
            Err(Error::NotFound) => Some(false),
            Err(_) => None,
        }
    }
    fn records(&mut self, folder: &str) -> Option<Vec<String>> {
        Some(fs::read_dir(folder).ok()?.map(|entry| entry.name).filter(|name| name_of(name).is_some()).collect())
    }
    fn make(&mut self, folder: &str) -> bool {
        fs::mkdir(folder) == 0 && fs::chmod_unix(folder, 0o700) == 0
    }
    fn copy(&mut self, from: &str, to: &str, record: &str) -> Option<bool> {
        let name = name_of(record)?;
        match load(&format!("{from}/{record}"), self.key, format!("{}{name}", self.old).as_bytes()) {
            Ok(secret) => store(&format!("{to}/{record}"), self.key, format!("{}{name}", self.new).as_bytes(), &secret).then_some(true),
            Err(Failed::Unreadable) => None,
            Err(_) => Some(false),
        }
    }
    fn mark(&mut self, file: &str) -> bool {
        write(file, b"1")
    }
    fn rename(&mut self, from: &str, to: &str) -> bool {
        // The copies and the new name are on the disk before anything is removed.
        fs::sync();
        let done = fs::rename(from, to) == 0;
        fs::sync();
        done
    }
    fn remove(&mut self, path: &str) -> bool {
        remove(path)
    }
    fn remove_folder(&mut self, folder: &str) -> bool {
        fs::remove_tree(folder)
    }
}

fn name_of(record: &str) -> Option<String> {
    String::from_utf8(crate::unhex(record)?).ok()
}

/// The names of the records in a folder that begin like this, without that
/// beginning. `None` if the folder cannot be read or the answer gets too long.
pub fn names(folder: &str, prefix: &str) -> Option<String> {
    /// Half of what a pipe holds, so it fits even if nobody reads yet.
    const LONGEST: usize = 128 * 1024;
    let mut answer = String::from("OK");
    if fs::lstat_result(folder, &mut [0; 7]) == Err(Error::NotFound) {
        return Some(answer);
    }
    for entry in fs::read_dir(folder).ok()? {
        let name = name_of(&entry.name);
        if let Some(name) = name.as_deref().and_then(|name| name.strip_prefix(prefix)) {
            if answer.len() + 1 + name.len() > LONGEST {
                return None;
            }
            answer.push('\t');
            answer.push_str(name);
        }
    }
    Some(answer)
}

/// The key of this computer. A new one is only made as long as there are no
/// records: with another key nobody could ever read them again.
pub fn master_key(root: &str, path: &str) -> Option<[u8; 32]> {
    match read(path) {
        Ok(key) if key.len() == 32 => return key.try_into().ok(),
        Err(Failed::Unreadable) => return None,
        _ if has_records(root, path) => return None,
        _ => {}
    }
    let mut key = [0u8; 32];
    (anyos_std::sys::random_strong(&mut key) && write(path, &key)).then_some(key)
}

fn has_records(root: &str, master: &str) -> bool {
    let own = master.rsplit('/').next().unwrap_or("");
    fs::read_dir(root).map_or(true, |mut all| all.any(|entry| !entry.name.starts_with('.') && entry.name != own))
}
