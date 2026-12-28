//! Sealed files, and the key that seals them.
//!
//! A record that is there but cannot be read is not a missing one. Who takes
//! it for that writes a new one over it, and what was in it is lost.
use alloc::{string::String, vec::Vec};
use anyos_std::{error::Error, fs};
use libtls::crypto::chacha20poly1305;

const VERSION: u8 = 1;
const HEAD: usize = 1 + 12 + 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failed {
    Missing,
    /// The disk gave an error, or the record is damaged.
    Unreadable,
}

impl Failed {
    pub fn answer(self) -> &'static str {
        match self {
            Failed::Missing => "ERR\tnot_found",
            Failed::Unreadable => "ERR\tio",
        }
    }
}

fn read(path: &str) -> Result<Vec<u8>, Failed> {
    fs::read_to_vec(path).map_err(|error| match error {
        Error::NotFound => Failed::Missing,
        _ => Failed::Unreadable,
    })
}

pub fn load(path: &str, key: &[u8; 32], aad: &[u8]) -> Result<Vec<u8>, Failed> {
    let record = read(path)?;
    if record.len() < HEAD || record[0] != VERSION {
        return Err(Failed::Unreadable);
    }
    let nonce = record[1..13].try_into().unwrap();
    let tag = record[13..HEAD].try_into().unwrap();
    let mut body = record[HEAD..].to_vec();
    if chacha20poly1305::decrypt(key, &nonce, aad, &mut body, &tag) { Ok(body) } else { Err(Failed::Unreadable) }
}

pub fn store(path: &str, key: &[u8; 32], aad: &[u8], secret: &[u8]) -> bool {
    let mut nonce = [0u8; 12];
    if !anyos_std::sys::random_strong(&mut nonce) {
        return false;
    }
    let (mut body, mut tag) = (secret.to_vec(), [0u8; 16]);
    chacha20poly1305::encrypt(key, &nonce, aad, &mut body, &mut tag);
    let record = [&[VERSION][..], &nonce, &tag, &body].concat();
    fs::write_bytes(path, &record).is_ok()
}

/// True if there is no such record afterwards.
pub fn remove(path: &str) -> bool {
    fs::unlink(path) == 0 || fs::lstat_result(path, &mut [0; 7]) == Err(Error::NotFound)
}

/// The names of the records in a folder that begin like this, without that
/// beginning. `None` if the folder cannot be read or holds too many.
pub fn names(folder: &str, prefix: &str) -> Option<Vec<String>> {
    const MOST: usize = 4000;
    if fs::lstat_result(folder, &mut [0; 7]) == Err(Error::NotFound) {
        return Some(Vec::new());
    }
    let all = fs::read_dir(folder).ok()?;
    let names: Vec<String> = all
        .filter_map(|entry| String::from_utf8(crate::unhex(&entry.name)?).ok()?.strip_prefix(prefix).map(String::from))
        .take(MOST + 1)
        .collect();
    (names.len() <= MOST).then_some(names)
}

/// The key of this computer. A new one is only made where none was: with
/// another key nobody could ever read the records again.
pub fn master_key(root: &str, path: &str) -> Option<[u8; 32]> {
    let mut found = read(path);
    for _ in 0..20 {
        if found != Err(Failed::Unreadable) {
            break;
        }
        anyos_std::process::sleep(50);
        found = read(path);
    }
    match found {
        Ok(key) if key.len() == 32 => return key.try_into().ok(),
        Err(Failed::Unreadable) => return None,
        // Cut off when it was written for the first time, before any record.
        Ok(_) if has_records(root, path) => return None,
        _ => {}
    }
    let mut key = [0u8; 32];
    if !anyos_std::sys::random_strong(&mut key) || fs::write_bytes(path, &key).is_err() {
        return None;
    }
    let _ = fs::chmod_unix(path, 0o600);
    (read(path).as_deref() == Ok(&key[..])).then_some(key)
}

fn has_records(root: &str, master: &str) -> bool {
    let own = master.rsplit('/').next().unwrap_or("");
    fs::read_dir(root).map_or(true, |mut all| all.any(|entry| !matches!(entry.name.as_str(), "." | "..") && entry.name != own))
}
