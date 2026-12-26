//! What a package says about itself, as lines of text in a fixed order.
//!
//! ```text
//! id org.example.paint
//! name Paint
//! version 1.4
//! publisher Example
//! arch x86_64
//! system 0.5.5800
//! rights filesystem,display
//! folder Resources
//! file 5120 SHA256 Resources/brush.png
//! program 88064 SHA256 Paint
//! ```
use crate::{Result, DAMAGED};
use alloc::{collections::BTreeSet, format, string::String, vec::Vec};
use core::cmp::Ordering;

pub const FILES_MAX: usize = 20_000;
pub const BYTES_MAX: u64 = 8 << 30;
/// The signed manifest lies under this name in the installed application.
pub const KEPT: &str = ".package";
/// The system cuts off paths above 255 bytes. This leaves room for the folders
/// that an application passes through.
const PATH_MAX: usize = 150;

/// Any application may ask for these.
const USUAL: [&str; 12] =
    ["filesystem", "network", "audio", "display", "process", "pipe", "shm", "event", "dll", "thread", "print", "camera"];
/// The list of publishers has to allow these one by one.
const SPECIAL: [&str; 7] = ["all", "device", "system", "compositor", "debug", "hypervisor", "manage_perms"];

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Folder(String),
    File { path: String, size: u64, sha256: [u8; 32], program: bool },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Manifest {
    pub id: String,
    /// Also the name of the folder in Applications, without `.app`
    pub name: String,
    pub version: String,
    pub publisher: String,
    pub arch: String,
    /// The oldest version of anyOS it runs on
    pub system: String,
    pub rights: Vec<String>,
    /// Folders come before what lies in them.
    pub items: Vec<Item>,
}

/// 1.10 is above 1.9, and 1.0 is the same as 1.
pub fn compare(a: &str, b: &str) -> Ordering {
    let number = |v: &str, i: usize| v.split('.').nth(i).and_then(|n| n.parse().ok()).unwrap_or(0u32);
    (0..4).map(|i| number(a, i).cmp(&number(b, i))).find(|o| o.is_ne()).unwrap_or(Ordering::Equal)
}
pub fn valid_version(v: &str) -> bool {
    v.split('.').count() <= 4 && v.split('.').all(|n| (1..=9).contains(&n.len()) && n.bytes().all(|c| c.is_ascii_digit()))
}
/// Small letters only, because granted rights lie in a file with this name.
pub fn valid_id(id: &str) -> bool {
    id.len() <= 100
        && id.split('.').count() > 1
        && id.split('.').all(|p| {
            !p.is_empty() && p.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        })
}
/// A name that means the same file on every file system
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && !name.ends_with(['.', ' '])
        && !name.starts_with(' ')
        && !name.chars().any(|c| c.is_control() || "/\\:*?\"<>|".contains(c))
}
/// Text for people, on one line
fn valid_title(text: &str) -> bool {
    text.len() <= 60 && valid_name(text) && !text.starts_with('.')
}
pub fn valid_right(right: &str) -> bool {
    USUAL.contains(&right) || SPECIAL.contains(&right)
}
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
pub fn unhex(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 || !text.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)) {
        return None;
    }
    let mut out = [0; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

impl Manifest {
    pub fn text(&self) -> String {
        let mut out = format!(
            "id {}\nname {}\nversion {}\npublisher {}\narch {}\nsystem {}\nrights {}\n",
            self.id, self.name, self.version, self.publisher, self.arch, self.system, self.rights.join(",")
        );
        for item in &self.items {
            out += &match item {
                Item::Folder(path) => format!("folder {path}\n"),
                Item::File { path, size, sha256, program } => {
                    format!("{} {size} {} {path}\n", if *program { "program" } else { "file" }, hex(sha256))
                }
            };
        }
        out
    }
    pub fn parse(text: &str) -> Result<Manifest> {
        let mut lines = text.strip_suffix('\n').ok_or(DAMAGED)?.split('\n');
        let mut value = |key: &str| {
            let line = lines.next().ok_or(DAMAGED)?;
            line.strip_prefix(key).and_then(|v| v.strip_prefix(' ')).map(String::from).ok_or(DAMAGED)
        };
        let mut m = Manifest {
            id: value("id")?,
            name: value("name")?,
            version: value("version")?,
            publisher: value("publisher")?,
            arch: value("arch")?,
            system: value("system")?,
            rights: value("rights")?.split(',').filter(|r| !r.is_empty()).map(String::from).collect(),
            items: Vec::new(),
        };
        for line in lines {
            if m.items.len() == FILES_MAX {
                return Err("The package has too many files.");
            }
            m.items.push(item(line).ok_or(DAMAGED)?);
        }
        m.check()?;
        // One text for one meaning
        if m.text() != text { Err(DAMAGED) } else { Ok(m) }
    }
    /// What holds for every package, whoever made it.
    pub fn check(&self) -> Result<()> {
        if !valid_id(&self.id) || !valid_title(&self.name) || !valid_title(&self.publisher) {
            return Err("The package has an invalid name or ID.");
        }
        if !valid_version(&self.version) || !valid_version(&self.system) || !valid_name(&self.arch) {
            return Err("The package has an invalid version.");
        }
        let rights: BTreeSet<_> = self.rights.iter().collect();
        if rights.len() != self.rights.len() || !self.rights.iter().all(|r| valid_right(r)) {
            return Err("The package asks for a right that this version of anyOS does not know.");
        }
        let bad = "The package contains an invalid path.";
        let mut folders = BTreeSet::new();
        let mut seen = BTreeSet::new();
        let mut bytes = 0u64;
        for item in &self.items {
            let path = item.path();
            // Upper and lower case name the same file. Some letters meet only
            // in upper case.
            let key = path.to_uppercase().to_lowercase();
            if path.len() > PATH_MAX || !path.split('/').all(valid_name) || key == KEPT {
                return Err(bad);
            }
            if path.rsplit_once('/').is_some_and(|(parent, _)| !folders.contains(parent)) || !seen.insert(key) {
                return Err(bad);
            }
            match item {
                Item::Folder(path) => {
                    folders.insert(path.as_str());
                }
                Item::File { size, .. } => bytes = bytes.saturating_add(*size),
            }
        }
        if bytes > BYTES_MAX {
            return Err("The package is too large.");
        }
        self.file("Info.conf").map(|_| ()).ok_or("The package contains no application.")
    }
    fn file(&self, wanted: &str) -> Option<u64> {
        self.items.iter().find_map(|item| match item {
            Item::File { path, size, .. } if path == wanted => Some(*size),
            _ => None,
        })
    }
    /// Unpacked size of all files
    pub fn bytes(&self) -> u64 {
        self.items.iter().map(|item| if let Item::File { size, .. } = item { *size } else { 0 }).sum()
    }
    /// Rights that need a permission of their own for the publisher
    pub fn special_rights(&self) -> impl Iterator<Item = &str> {
        self.rights.iter().map(String::as_str).filter(|r| SPECIAL.contains(r))
    }
    /// The system reads `Info.conf`, not the manifest. Both have to say the same.
    pub fn agrees_with(&self, info: &str) -> Result<()> {
        let bad = "The description of the application does not fit the package.";
        // As the system reads it, but no key twice
        let value = |key: &str| {
            let mut all = info
                .split('\n')
                .map(str::trim)
                .filter(|l| !l.starts_with('#'))
                .filter_map(|l| l.split_once('='))
                .filter(|(k, _)| k.trim() == key)
                .map(|(_, v)| v.trim());
            match (all.next(), all.next()) {
                (_, Some(_)) => Err(bad),
                (value, None) => Ok(value.unwrap_or("")),
            }
        };
        let rights: BTreeSet<_> = value("capabilities")?.split(',').map(str::trim).filter(|r| !r.is_empty()).collect();
        let fits = value("id")? == self.id
            && value("name")? == self.name
            && value("version")? == self.version
            && self.file(value("exec")?).is_some()
            && rights == self.rights.iter().map(String::as_str).collect();
        if fits { Ok(()) } else { Err(bad) }
    }
}
impl Item {
    pub fn path(&self) -> &str {
        match self {
            Item::Folder(path) | Item::File { path, .. } => path,
        }
    }
}
fn item(line: &str) -> Option<Item> {
    let (kind, rest) = line.split_once(' ')?;
    if kind == "folder" {
        return Some(Item::Folder(rest.into()));
    }
    let mut parts = rest.splitn(3, ' ');
    let (size, sum, path) = (parts.next()?.parse().ok()?, unhex(parts.next()?)?, parts.next()?.into());
    matches!(kind, "file" | "program").then_some(Item::File { path, size, sha256: sum, program: kind == "program" })
}
