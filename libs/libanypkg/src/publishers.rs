//! Who may publish which applications. A root key signs the list:
//!
//! ```text
//! anypkg-publishers 1
//! serial 7
//! publisher KEY org.example.*,org.example-tools.paint - Example
//! blocked KEY
//! minimum org.example.paint 1.3
//! ```
//! A publisher line has the key, the IDs, special rights or `-`, and the name.
//! A publisher may have several lines, so that a new key works beside the old
//! one. `minimum` refuses versions with a known fault.
use crate::manifest::{compare, unhex, valid_id, valid_right, valid_version};
use crate::{Package, Result};
use alloc::{string::String, vec::Vec};
use libtls::crypto::ed25519;

const BAD: &str = "The list of publishers is damaged.";
const SEAL: usize = 96;

struct Publisher {
    key: [u8; 32],
    ids: Vec<String>,
    rights: Vec<String>,
    name: String,
}
#[derive(Default)]
pub struct List {
    pub serial: u64,
    publishers: Vec<Publisher>,
    blocked: Vec<[u8; 32]>,
    minimum: Vec<(String, String)>,
}

/// What the computer brings along.
pub struct Computer<'a> {
    /// Version of anyOS
    pub system: &'a str,
    pub arch: &'a str,
}

impl List {
    /// The list of a file, if one of `roots` has signed it.
    pub fn open(file: &[u8], roots: &[[u8; 32]]) -> Result<List> {
        if file.len() < SEAL {
            return Err(BAD);
        }
        let (seal, text) = file.split_at(SEAL);
        let root = roots.iter().find(|root| root[..] == seal[..32]).ok_or("Nobody anyOS trusts has signed the list of publishers.")?;
        if !ed25519::verify(root, text, &seal[32..]) {
            return Err(BAD);
        }
        Self::parse(core::str::from_utf8(text).map_err(|_| BAD)?)
    }
    pub(crate) fn parse(text: &str) -> Result<List> {
        Self::read(text).ok_or(BAD)
    }
    fn read(text: &str) -> Option<List> {
        let mut lines = text.strip_suffix('\n')?.split('\n');
        if lines.next()? != "anypkg-publishers 1" {
            return None;
        }
        let mut list = List { serial: lines.next()?.strip_prefix("serial ")?.parse().ok()?, ..List::default() };
        for line in lines {
            let (kind, rest) = line.split_once(' ')?;
            match kind {
                "publisher" => {
                    let mut parts = rest.splitn(4, ' ');
                    let key = unhex(parts.next()?)?;
                    let ids: Vec<String> = parts.next()?.split(',').map(String::from).collect();
                    let rights: Vec<String> = parts.next()?.split(',').filter(|r| *r != "-").map(String::from).collect();
                    let name = parts.next().filter(|n| !n.is_empty())?.into();
                    if !ids.iter().all(|id| valid_id(id.strip_suffix(".*").unwrap_or(id))) || !rights.iter().all(|r| valid_right(r)) {
                        return None;
                    }
                    list.publishers.push(Publisher { key, ids, rights, name });
                }
                "blocked" => list.blocked.push(unhex(rest)?),
                "minimum" => {
                    let (id, version) = rest.split_once(' ').filter(|(id, v)| valid_id(id) && valid_version(v))?;
                    list.minimum.push((id.into(), version.into()));
                }
                _ => return None,
            }
        }
        Some(list)
    }
    /// Whether this computer may install the package. `installed` is the
    /// package that the same application came from.
    pub fn allow(&self, package: &Package, installed: Option<&Package>, computer: &Computer) -> Result<()> {
        let m = &package.manifest;
        if self.blocked.contains(&package.key) {
            return Err("The key of this publisher was blocked. The package is not installed.");
        }
        let owner = self
            .publishers
            .iter()
            .find(|p| p.key == package.key && p.name == m.publisher && p.ids.iter().any(|pattern| covers(pattern, &m.id)))
            .ok_or("anyOS does not know the publisher of this package.")?;
        if !m.special_rights().all(|right| owner.rights.iter().any(|r| r == right)) {
            return Err("The package asks for rights that its publisher may not use.");
        }
        if self.minimum.iter().any(|(id, version)| *id == m.id && compare(&m.version, version).is_lt()) {
            return Err("This version has a known fault. Use a newer one.");
        }
        if m.arch != computer.arch {
            return Err("The package is for another processor.");
        }
        if compare(computer.system, &m.system).is_lt() {
            return Err("The package needs a newer version of anyOS.");
        }
        match installed.map(|old| &old.manifest) {
            Some(old) if old.id != m.id || old.publisher != m.publisher => {
                Err("Another application with this name is installed.")
            }
            Some(old) if compare(&m.version, &old.version).is_lt() => {
                Err("A newer version is installed. Remove it first to go back.")
            }
            _ => Ok(()),
        }
    }
}
/// `org.example.*` covers everything below `org.example`.
fn covers(pattern: &str, id: &str) -> bool {
    match pattern.strip_suffix('*') {
        Some(start) => id.len() > start.len() && id.starts_with(start),
        None => pattern == id,
    }
}
