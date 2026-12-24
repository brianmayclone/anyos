//! The `known_hosts` file of OpenSSH.

use crate::keys::{base64, kind, unbase64};
use alloc::string::String;
use alloc::vec::Vec;
use libtls::crypto::sha1::sha1;

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Known {
    /// This key is stored for the host.
    Yes,
    /// Nothing is stored for the host.
    No,
    /// Other keys are stored for the host, or this one is revoked.
    Changed,
}

/// Name of a host in the file: with the port unless it is 22.
pub fn name(host: &str, port: u16) -> String {
    let host = host.to_ascii_lowercase();
    if port == 22 { host } else { alloc::format!("[{host}]:{port}") }
}

pub fn find(file: &str, name: &str, key: &[u8]) -> Known {
    let mut known = Known::No;
    for (revoked, stored) in entries(file, name) {
        match (stored == key, revoked) {
            (true, true) => return Known::Changed,
            (true, false) => known = Known::Yes,
            (false, false) if known == Known::No => known = Known::Changed,
            _ => {}
        }
    }
    known
}

/// Kinds of the keys stored for a host. The server is asked for these first,
/// so that a host with several keys shows the one that is known.
pub fn kinds(file: &str, name: &str) -> Vec<String> {
    entries(file, name).filter(|entry| !entry.0).map(|entry| kind(&entry.1).into()).collect()
}

/// The line to add for a host.
pub fn line(name: &str, key: &[u8]) -> String {
    alloc::format!("{name} {} {}\n", kind(key), base64(key))
}

fn entries<'a>(file: &'a str, name: &'a str) -> impl Iterator<Item = (bool, Vec<u8>)> + 'a {
    file.lines().filter_map(move |line| {
        let mut words = line.split_whitespace();
        let mut hosts = words.next()?;
        let revoked = hosts == "@revoked";
        if revoked {
            hosts = words.next()?;
        }
        // Certificates are not supported, comments are no hosts.
        if hosts.starts_with(['#', '@']) || !matches(hosts, name) {
            return None;
        }
        let _kind = words.next()?;
        Some((revoked, unbase64(words.next()?)?))
    })
}

fn matches(hosts: &str, name: &str) -> bool {
    if let Some(hashed) = hosts.strip_prefix("|1|") {
        let Some((salt, hash)) = hashed.split_once('|') else { return false };
        return match (unbase64(salt), unbase64(hash)) {
            (Some(salt), Some(hash)) => hmac_sha1(&salt, name.as_bytes())[..] == hash[..],
            _ => false,
        };
    }
    let mut found = false;
    for pattern in hosts.split(',') {
        match pattern.strip_prefix('!') {
            Some(pattern) if wildcard(pattern.as_bytes(), name.as_bytes()) => return false,
            None if wildcard(pattern.as_bytes(), name.as_bytes()) => found = true,
            _ => {}
        }
    }
    found
}

fn wildcard(pattern: &[u8], name: &[u8]) -> bool {
    // Position to go back to after the last star.
    let (mut p, mut n, mut star) = (0, 0, None);
    while n < name.len() {
        match pattern.get(p) {
            Some(b'*') => {
                star = Some((p + 1, n));
                p += 1;
            }
            Some(c) if *c == b'?' || c.eq_ignore_ascii_case(&name[n]) => {
                p += 1;
                n += 1;
            }
            _ => {
                let Some((after, at)) = star else { return false };
                star = Some((after, at + 1));
                (p, n) = (after, at + 1);
            }
        }
    }
    pattern[p..].iter().all(|c| *c == b'*')
}

fn hmac_sha1(key: &[u8], message: &[u8]) -> [u8; 20] {
    let mut block = [0; 64];
    if key.len() > 64 {
        block[..20].copy_from_slice(&sha1(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let mut inner: Vec<u8> = block.iter().map(|byte| byte ^ 0x36).collect();
    inner.extend_from_slice(message);
    let mut outer: Vec<u8> = block.iter().map(|byte| byte ^ 0x5c).collect();
    outer.extend_from_slice(&sha1(&inner));
    sha1(&outer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_hosts() {
        let key = |n: u8| [&[0, 0, 0, 11][..], b"ssh-ed25519", &[0, 0, 0, 1, n]].concat();
        let salt = [9; 20];
        let mut file = String::from("# comment\n\nbroken\n");
        file += &line("one,10.0.0.1", &key(1));
        file += &line(&name("one", 2222), &key(2));
        file += &line("*.lan,!bad.lan", &key(3));
        file += &line(&format!("|1|{}|{}", base64(&salt), base64(&hmac_sha1(&salt, b"hidden"))), &key(4));
        file += &format!("@revoked {}", line("*", &key(5)));
        assert_eq!(find(&file, "one", &key(1)), Known::Yes);
        assert_eq!(find(&file, "10.0.0.1", &key(1)), Known::Yes);
        assert_eq!(find(&file, "one", &key(2)), Known::Changed);
        assert_eq!(find(&file, &name("ONE", 2222), &key(2)), Known::Yes);
        assert_eq!(find(&file, "a.lan", &key(3)), Known::Yes);
        assert_eq!(find(&file, "bad.lan", &key(3)), Known::No);
        assert_eq!(find(&file, "hidden", &key(4)), Known::Yes);
        assert_eq!(find(&file, "new", &key(1)), Known::No);
        assert_eq!(find(&file, "new", &key(5)), Known::Changed);
        assert_eq!(kinds(&file, "one"), ["ssh-ed25519"]);
    }

    #[test]
    fn hmac_of_rfc2202() {
        assert_eq!(hmac_sha1(b"Jefe", b"what do ya want for nothing?"), [
            0xef, 0xfc, 0xdf, 0x6a, 0xe5, 0xeb, 0x2f, 0xa2, 0xd2, 0x74, 0x16, 0xd5, 0xf1, 0x84, 0xdf, 0x9c, 0x25,
            0x9a, 0x7c, 0x79,
        ]);
    }
}
