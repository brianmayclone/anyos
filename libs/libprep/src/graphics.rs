// SPDX-License-Identifier: MIT
//! Drivers of graphics cards from the Microsoft Update Catalog. A package has up
//! to two gigabytes, so the caller keeps it on a disk, and everything here
//! handles one file at a time. What is stored is what System Update stores:
//! anyOS starts the driver by itself when its desktop comes up first.
use crate::{drivers::{ask, image}, Net};
use alloc::{
    collections::{BTreeMap, BTreeSet},
    format,
    string::{String, ToString},
    vec::Vec,
};
use libinf::{signature::Catalog, Hardware, Inf, Match};
pub use libwindrivers::catalog::{Archive, Entry};
use libwindrivers::{attempts, catalog, package, Digests};

/// Largest archive, and largest file in it
pub const ARCHIVE_LIMIT: usize = 2 << 30;
const FILE_LIMIT: usize = 256 << 20;
/// Entries whose boards are looked up, and how many of them are offered. Before
/// the first one for every board stand many for the computers of one maker.
const LOOKS: usize = 25;
const OFFERS: usize = 2;
const CONF: &str = "install.conf";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Card {
    pub vendor: u16,
    pub device: u16,
    /// Vendor and number of the board. Without it only drivers for every board
    /// are offered: many are for the computers of one maker.
    pub board: Option<[u16; 2]>,
    pub revision: u16,
}
impl Card {
    /// anyOS starts the driver of this card by itself. That of a virtual
    /// machine needs none.
    pub fn served(&self) -> bool {
        matches!(self.vendor, 0x10de | 0x1002 | 0x8086)
            && attempts::rule([self.vendor, self.device]) == attempts::Rule::Itself
    }
    /// Folder of the package in the installer
    pub fn place(&self) -> String {
        format!("System/Drivers/nt/{:04x}-{:04x}", self.vendor, self.device)
    }
    fn hardware(&self) -> Hardware {
        Hardware { usb: false, vendor: self.vendor, device: self.device, subsystem: self.board, revision: self.revision }
    }
}

/// Drivers that Microsoft offers for this card, the best one first. Each has a
/// title, a version and a size to show before anything is loaded.
pub fn offers<N: Net>(net: &N, card: &Card) -> Result<Vec<Entry>, N::Error> {
    if let Some(board) = card.board {
        let own = fitting(net, card, &catalog::search_board(card.vendor, card.device, board))?;
        if !own.is_empty() {
            return Ok(own);
        }
    }
    fitting(net, card, &catalog::search(false, card.vendor, card.device))
}
/// The entries that name this board, one for each archive
fn fitting<N: Net>(net: &N, card: &Card, url: &str) -> Result<Vec<Entry>, N::Error> {
    let page = ask(net, url, None, &["_updateMatches\"", "_noResultText\""])?.ok_or_else(|| N::odd("catalog"))?;
    let (mut kept, mut asked) = (Vec::new(), BTreeSet::new());
    for entry in catalog::entries(&page).into_iter().filter(|e| e.bytes <= ARCHIVE_LIMIT) {
        if kept.len() == OFFERS || asked.len() == LOOKS {
            break;
        }
        if !asked.insert((entry.version.clone(), entry.bytes)) {
            continue;
        }
        let page = ask(net, &catalog::details(&entry.id), None, &[catalog::DEVICES])?.ok_or_else(|| N::odd("catalog"))?;
        if catalog::names(&page, card.vendor, card.device, card.board) {
            kept.push(entry);
        }
    }
    Ok(kept)
}
/// Where the archive of an offer is, and its checksum
pub fn archive<N: Net>(net: &N, offer: &Entry) -> Result<Archive, N::Error> {
    let answer = ask(net, catalog::DOWNLOAD, Some(&catalog::form(&offer.id)), &["downloadInformation["])?;
    answer.and_then(|page| catalog::archive(&page)).ok_or_else(|| N::odd("catalog"))
}

/// An unpacked archive
pub trait Folder {
    /// Paths below the folder with `/`, and sizes
    fn files(&self) -> &[(String, u64)];
    fn load(&self, path: &str) -> Option<Vec<u8>>;
}
fn base(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or("")
}
/// A file below the folder of the INF, the closest one first
fn locate<'a>(files: &'a [(String, u64)], inside: &str, name: &str) -> Option<&'a (String, u64)> {
    let same = files.iter().filter(|(p, n)| {
        p.starts_with(inside) && base(p).eq_ignore_ascii_case(name) && *n > 0 && *n <= FILE_LIMIT as u64
    });
    same.min_by_key(|(p, _)| p.matches('/').count())
}
/// Vendors store some files as `name.dl_`.
fn packed(name: &str) -> Option<String> {
    let mut short = name.to_string();
    short.pop()?;
    short.push('_');
    Some(short)
}
fn open(data: Vec<u8>) -> Option<Vec<u8>> {
    if data.starts_with(b"SZDD") {
        return libcab::szdd::open(&data, FILE_LIMIT);
    }
    let cabinet = libcab::Cabinet::open(&data)?;
    let [file] = &cabinet.files[..] else { return None };
    Some(cabinet.data(file).to_vec())
}

/// The driver for a card in an unpacked archive
pub struct Package {
    /// Name of the card
    pub name: String,
    pub version: String,
    pub date: String,
    /// Names of all files to store, sorted without regard to case
    pub names: Vec<String>,
    /// Files that were read already, by their name
    known: BTreeMap<String, Vec<u8>>,
    /// Folder of the INF
    inside: String,
    image: String,
    signed: Catalog,
}
impl Package {
    /// One of `names` as it is stored. None if it is missing or differs from
    /// what Microsoft signed: then nothing of the package may be used.
    pub fn read(&self, from: &impl Folder, name: &str) -> Option<Vec<u8>> {
        if let Some(data) = self.known.get(name) {
            return Some(data.clone());
        }
        let data = contents(from, &self.inside, name)?;
        let good = self.signed.covers::<Digests>(&data)
            // The kernel starts a driver by the kind of its file, whatever the INF says.
            && (!name.eq_ignore_ascii_case(&self.image) || image::model(&data) == Some("display"));
        good.then_some(data)
    }
}
fn contents(from: &impl Folder, inside: &str, name: &str) -> Option<Vec<u8>> {
    if let Some((path, _)) = locate(from.files(), inside, name) {
        return from.load(path);
    }
    open(from.load(&locate(from.files(), inside, &packed(name)?)?.0)?)
}

/// Choose the driver for a card. The INF and the driver are checked here, every
/// other file when it is read.
pub fn pick(from: &impl Folder, card: &Card) -> Option<Package> {
    let hardware = card.hardware();
    let mut best: Option<((Match, core::cmp::Reverse<[u32; 4]>), Package)> = None;
    for (path, size) in from.files() {
        if !path.to_ascii_lowercase().ends_with(".inf") || *size > libinf::LIMIT as u64 {
            continue;
        }
        let Some(text) = from.load(path).filter(|t| libinf::mentions(t, &[hardware])) else { continue };
        let Some(inf) = Inf::parse(&text) else { continue };
        let Some(fit) = inf.find(&hardware) else { continue };
        let Some(mut setup) = inf.setup(&fit).filter(|s| s.display) else { continue };
        let (date, version) = inf.version();
        let order = (fit.clone(), core::cmp::Reverse(catalog::numbers(&version).unwrap_or_default()));
        if best.as_ref().is_some_and(|(known, _)| *known <= order) {
            continue;
        }
        let inside = &path[..path.len() - base(path).len()];
        let Some((list, _)) = locate(from.files(), inside, &inf.catalog()) else { continue };
        let Some(bytes) = from.load(list) else { continue };
        let Some(signed) = Catalog::verify::<Digests>(&bytes).filter(|s| s.covers::<Digests>(&text)) else { continue };
        // An image of a disc has no upper and lower case. anyOS reads it as lower case.
        for path in setup.user.iter_mut().flat_map(|(_, paths)| paths) {
            *path = path.to_ascii_lowercase();
        }
        let about = [&inf.provider()[..], &version, &date];
        let conf = package::device([card.vendor, card.device])
            + package::DISPLAY
            + &package::notes(&base(path).to_ascii_lowercase(), about, &fit, &setup);
        let known = BTreeMap::from([
            (base(path).to_ascii_lowercase(), text),
            (base(list).to_ascii_lowercase(), bytes),
            (CONF.to_string(), conf.into_bytes()),
        ]);
        let wanted: BTreeSet<String> = setup.needed().chain([&setup.image]).map(|n| n.to_ascii_lowercase()).collect();
        // These two belong to anyOS and never come from a package.
        let own = wanted.iter().any(|n| n == CONF || n == "driver.conf");
        let there = |n: &String| {
            known.contains_key(n)
                || locate(from.files(), inside, n).is_some()
                || packed(n).is_some_and(|p| locate(from.files(), inside, &p).is_some())
        };
        if own || !wanted.iter().all(there) {
            continue;
        }
        let names: BTreeSet<String> = wanted.into_iter().chain(known.keys().cloned()).collect();
        let package = Package {
            // Written in several parts, `"Name" "530"`
            name: fit.name.replace('"', ""),
            version,
            date,
            names: names.into_iter().collect(),
            known,
            inside: inside.to_string(),
            image: setup.image.to_ascii_lowercase(),
            signed,
        };
        if package.read(from, &package.image).is_some() {
            best = Some((order, package));
        }
    }
    best.map(|(_, package)| package)
}

#[cfg(all(test, feature = "host"))]
#[path = "graphics_tests.rs"]
mod tests;
