//! Windows driver packages from the Microsoft Update Catalog. Search, archive,
//! INF and signature are handled by the same code as in anyOS itself.
use crate::{chips::Chip, Net};
use alloc::{
    collections::{BTreeMap, BTreeSet},
    format,
    string::{String, ToString},
    vec::Vec,
};
use libinf::{
    signature::{Catalog, Crypto},
    Hardware, Inf,
};
use libtls::crypto::{bignum::BigUint, rsa, sha1, sha256::sha256};

#[allow(dead_code)]
#[path = "../../../bin/sysupdate/src/windows_catalog.rs"]
mod catalog;
#[allow(dead_code)]
#[path = "../../../drivers/nt/image.rs"]
mod image;

const ARCHIVE_LIMIT: usize = 200 << 20;
/// Different archives to compare. Makers of computers have their own editions
/// that know only their own boards.
const TRIES: usize = 4;
/// Entries to look at. Many hold the same archive.
const ENTRIES: usize = 10;

struct Tls;
impl Crypto for Tls {
    fn sha1(data: &[u8]) -> [u8; 20] {
        sha1::sha1(data)
    }
    fn sha256(data: &[u8]) -> [u8; 32] {
        sha256(data)
    }
    fn rsa(modulus: &[u8], exponent: &[u8], signature: &[u8], hash: &[u8; 32]) -> bool {
        let key = rsa::RsaPublicKey {
            n: BigUint::from_be_bytes(modulus),
            e: BigUint::from_be_bytes(exponent),
        };
        rsa::verify_pkcs1_v15(&key, signature, hash, rsa::HashAlgorithm::Sha256)
    }
}

pub struct Package {
    pub version: String,
    pub date: u32,
    /// Boards that the package names, plus one if it takes any board
    pub boards: usize,
    /// Plain names. The kernel looks for them in one folder.
    pub files: BTreeMap<String, Vec<u8>>,
}

fn base(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or("")
}
/// Boards that an INF names for a chip
fn boards(inf: &[u8], usb: bool, id: (u16, u16)) -> BTreeSet<[u16; 2]> {
    let text: Vec<u8> = inf.iter().filter(|c| **c != 0).map(u8::to_ascii_uppercase).collect();
    let start = format!("PCI\\VEN_{:04X}&DEV_{:04X}&SUBSYS_", id.0, id.1).into_bytes();
    let mut found = BTreeSet::new();
    if usb {
        return found;
    }
    for at in 0..text.len().saturating_sub(start.len() + 8) {
        if text[at] != b'P' || !text[at..].starts_with(&start) {
            continue;
        }
        let n = core::str::from_utf8(&text[at + start.len()..at + start.len() + 8]);
        if let Some(n) = n.ok().and_then(|n| u32::from_str_radix(n, 16).ok()) {
            found.insert([n as u16, (n >> 16) as u16]);
        }
    }
    found
}
/// Best driver for a chip in an unpacked archive. Everything that it needs is
/// signed by Microsoft and unchanged.
pub fn pick(all: &BTreeMap<String, Vec<u8>>, chip: &Chip) -> Option<Package> {
    let mut best: Option<Package> = None;
    for (path, inf) in all.iter().filter(|(p, b)| p.to_ascii_lowercase().ends_with(".inf") && b.len() <= libinf::LIMIT) {
        let folder = &path[..path.len() - base(path).len()];
        let locate = |name: &str| {
            let same = all.iter().filter(|(p, b)| p.starts_with(folder) && base(p).eq_ignore_ascii_case(name) && !b.is_empty());
            same.min_by_key(|(p, _)| p.matches('/').count())
        };
        let Some(parsed) = Inf::parse(inf) else { continue };
        let mut names = BTreeSet::new();
        let mut known = 0;
        for id in chip.ids {
            let hardware = |subsystem| Hardware { usb: chip.usb, vendor: id.0, device: id.1, subsystem, revision: 0 };
            let own = boards(inf, chip.usb, *id).into_iter().map(|b| hardware(Some(b)));
            for hw in core::iter::once(hardware(None)).chain(own) {
                let Some(setup) = parsed.find(&hw).and_then(|fit| parsed.setup(&fit)) else { continue };
                // A driver of a kind that the kernel can run, with all its files
                let runs = locate(&setup.image).is_some_and(|(_, b)| image::model(b).is_some());
                if runs && setup.needed().all(|n| locate(n).is_some()) {
                    known += 1;
                    names.extend(setup.needed().cloned());
                    names.insert(setup.image.clone());
                }
            }
        }
        if known == 0 {
            continue;
        }
        let Some((list, bytes)) = locate(&parsed.catalog()) else { continue };
        let Some(signed) = Catalog::verify::<Tls>(bytes) else { continue };
        let mut files = BTreeMap::from([(base(path).to_string(), inf.clone())]);
        for name in &names {
            let (path, bytes) = locate(name)?;
            files.insert(base(path).to_string(), bytes.clone());
        }
        if !files.values().all(|b| signed.covers::<Tls>(b)) {
            continue;
        }
        files.insert(base(list).to_string(), bytes.clone());
        let (date, version) = parsed.version();
        let mut n = date.split('/').map(|p| p.trim().parse().unwrap_or(0u32));
        let (m, d, y) = (n.next().unwrap_or(0), n.next().unwrap_or(0), n.next().unwrap_or(0));
        let date = y * 10_000 + m * 100 + d;
        if best.as_ref().is_none_or(|b| (b.boards, b.date) < (known, date)) {
            best = Some(Package { version, date, boards: known, files });
        }
    }
    best
}

fn unpack(archive: &[u8]) -> Option<BTreeMap<String, Vec<u8>>> {
    let cab = libcab::Cabinet::open(archive)?;
    Some(cab.files.iter().map(|f| (f.name.clone(), cab.data(f).to_vec())).collect())
}

/// Ask the catalog. When it is busy it answers with an error page, which would
/// look like a driver that is not there. Good pages contain one of `marks`.
fn ask<N: Net>(net: &N, url: &str, form: Option<&str>, marks: &[&str]) -> Result<Option<String>, N::Error> {
    for pause in [0, 1, 3, 6] {
        net.wait(pause)?;
        let page = net.text(url, form)?;
        if marks.iter().any(|m| page.contains(m)) {
            return Ok(Some(page));
        }
    }
    Ok(None)
}

/// Search, download and check. `None` if the catalog has nothing suitable. The
/// second value is false if an entry could not be looked at.
pub fn fetch<N: Net>(net: &N, chip: &Chip, progress: &mut dyn FnMut(u64, u64)) -> Result<(Option<Package>, bool), N::Error> {
    let mut whole = true;
    let mut best: Option<Package> = None;
    let mut seen = BTreeSet::new();
    let mut entries = Vec::new();
    for id in chip.ids {
        let page = ask(net, &catalog::search(chip.usb, id.0, id.1), None, &["_updateMatches\"", "_noResultText\""])?;
        let page = page.ok_or_else(|| N::odd("catalog"))?;
        let fit = catalog::entries(&page).into_iter().filter(|e| e.bytes <= ARCHIVE_LIMIT);
        entries.push(fit.take(ENTRIES).collect::<Vec<_>>());
    }
    // One of each chip in turn
    let rows = entries.iter().map(Vec::len).max().unwrap_or(0);
    let mixed = (0..rows).flat_map(|n| entries.iter().filter_map(move |e| e.get(n)));
    for entry in mixed {
        if seen.len() == TRIES {
            break;
        }
        let Some(answer) = ask(net, catalog::DOWNLOAD, Some(&catalog::form(&entry.id)), &["downloadInformation["])? else {
            whole = false;
            continue;
        };
        let Some(archive) = catalog::archive(&answer) else { continue };
        if !seen.insert(archive.sha256) {
            continue;
        }
        let bytes = net.bytes(&archive.url, ARCHIVE_LIMIT, progress)?;
        if sha256(&bytes) != archive.sha256 {
            return Err(N::damaged());
        }
        let Some(found) = unpack(&bytes).and_then(|all| pick(&all, chip)) else { continue };
        if best.as_ref().is_none_or(|b| (b.boards, b.date) < (found.boards, found.date)) {
            best = Some(found);
        }
    }
    Ok((best, whole))
}
