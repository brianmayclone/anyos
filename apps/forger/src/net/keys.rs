//! Keys on the disk: the own ones, and those of servers somebody has been to.

use alloc::format;
use alloc::string::String;

use super::access::Key;
use super::rules::unhex;
use crate::files;
use crate::save::{data_root, mkdir_p};

/// The key of the player, and of games opened on this machine.
pub const PLAYER: &str = "player.key";
pub const SERVER: &str = "server.key";
const SERVERS: &str = "servers.txt";
/// Servers that are remembered at most.
const MOST: usize = 500;

/// Strong random numbers, or nothing: a guessed key would be worse than none.
pub fn fresh<const N: usize>() -> Option<[u8; N]> {
    let mut out = [0; N];
    anyos_std::sys::random_strong(&mut out).then_some(out)
}

fn hex(key: &[u8]) -> String {
    key.iter().map(|b| format!("{:02x}", b)).collect()
}

/// Write a file only its owner may read.
pub fn keep(name: &str, text: &str) -> bool {
    let root = data_root();
    mkdir_p(&root);
    files::replace(&format!("{}/{}", root, name), text.as_bytes(), true)
}

pub fn read(name: &str) -> Option<String> {
    files::read(&format!("{}/{}", data_root(), name))
}

/// A key of this machine; it is made at the first use. A file that cannot be
/// read is not replaced, as the names on servers hang on it.
pub fn own(name: &str) -> Option<Key> {
    match read(name) {
        Some(text) if !text.trim().is_empty() => unhex(text.trim()),
        _ => {
            let key: Key = fresh()?;
            keep(name, &hex(&key)).then_some(key)
        }
    }
}

/// The key a server had the last time.
pub fn known(address: &str) -> Option<Key> {
    let all = read(SERVERS)?;
    all.lines().find_map(|line| line.split_once(' ').filter(|(_, a)| *a == address).and_then(|(key, _)| unhex(key)))
}

pub fn remember(address: &str, key: &Key) {
    if known(address).as_ref() == Some(key) {
        return;
    }
    let old = read(SERVERS).unwrap_or_default();
    let mut all = format!("{} {}\n", hex(key), address);
    for line in old.lines().filter(|l| l.split_once(' ').is_some_and(|(_, a)| a != address)).take(MOST - 1) {
        all.push_str(line);
        all.push('\n');
    }
    keep(SERVERS, &all);
}
