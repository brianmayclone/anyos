//! Drivers of graphics cards on this computer. Search and checks are in libprep.
//! A package has gigabytes, so it is unpacked to the cache and read from there.
use crate::{
    job,
    net::{self, Error, Result, Stop},
};
use libprep::graphics::{archive, pick, Card, Entry, Folder, Package};
use std::{
    cell::RefCell,
    fs, io,
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

/// Written last. It names the offer whose files are complete.
const NOTE: &str = "package.id";

pub struct Unpacked {
    root: PathBuf,
    files: Vec<(String, u64)>,
}
impl Unpacked {
    fn open(root: &Path) -> io::Result<Self> {
        let (mut files, mut open) = (Vec::new(), vec![String::new()]);
        while let Some(inside) = open.pop() {
            for e in fs::read_dir(root.join(&inside))? {
                let e = e?;
                let Ok(name) = e.file_name().into_string() else { continue };
                let (path, kind) = (format!("{inside}{name}"), e.file_type()?);
                if kind.is_dir() {
                    open.push(path + "/");
                } else if kind.is_file() {
                    files.push((path, e.metadata()?.len()));
                }
            }
        }
        files.sort();
        Ok(Self { root: root.into(), files })
    }
}
impl Folder for Unpacked {
    fn files(&self) -> &[(String, u64)] {
        &self.files
    }
    fn load(&self, path: &str) -> Option<Vec<u8>> {
        fs::read(self.root.join(path)).ok()
    }
}
/// A card that the user chose, and what Microsoft offers for it
#[derive(Clone)]
pub struct Wanted {
    pub card: Card,
    pub name: String,
    pub offers: Vec<Entry>,
}
impl Wanted {
    /// What the installer grows by at least. The files are larger than their archive.
    pub fn grows(&self) -> u64 {
        self.offers.first().map_or(0, |o| o.bytes as u64 * 2)
    }
    /// Bytes that still have to be loaded
    pub fn missing(&self, cache: &Path) -> u64 {
        match self.offers.iter().any(|o| is_kept(cache, &self.card, o)) {
            true => 0,
            false => self.offers.first().map_or(0, |o| o.bytes as u64),
        }
    }
}
/// A checked driver for a card
pub struct Ready {
    pub card: Card,
    pub package: Package,
    from: Unpacked,
}
impl Ready {
    /// Paths in the installer, in the order that `iso::add_each` wants
    pub fn paths(&self) -> Vec<String> {
        self.package.names.iter().map(|n| format!("{}/{n}", self.card.place())).collect()
    }
    /// Space that the files need in the installer. Packed ones need more, which is
    /// found when they are added.
    pub fn bytes(&self) -> u64 {
        let size = |n: &String| {
            let short = format!("{}_", &n[..n.len().saturating_sub(1)]);
            let is = |p: &str, n: &str| p.rsplit('/').next().is_some_and(|b| b.eq_ignore_ascii_case(n));
            let find = |n: &str| self.from.files.iter().filter(|(p, _)| is(p, n)).map(|f| f.1 + 4096).max();
            find(n).or_else(|| find(&short).map(|s| s * 2)).unwrap_or(4096)
        };
        self.package.names.iter().map(size).sum()
    }
    /// A file by its path in the installer, checked against the signature
    pub fn load(&self, path: &str) -> io::Result<Vec<u8>> {
        let name = path.rsplit('/').next().unwrap_or("");
        let bad = || io::Error::new(io::ErrorKind::InvalidData, format!("{name} is damaged"));
        self.package.read(&self.from, name).ok_or_else(bad)
    }
}

fn folder(cache: &Path, card: &Card) -> PathBuf {
    cache.join("graphics").join(format!("{:04x}-{:04x}", card.vendor, card.device))
}
/// The files of this offer are here.
pub fn is_kept(cache: &Path, card: &Card, offer: &Entry) -> bool {
    fs::read_to_string(folder(cache, card).join(NOTE)).is_ok_and(|id| id == offer.id)
}
/// Space that the cache needs at least to load an offer: the archive, and its
/// files, which are larger
pub fn space(offer: &Entry) -> u64 {
    offer.bytes as u64 * 4
}

/// Unpack piece by piece. None for a damaged archive.
fn unpack(from: &Path, to: &Path, stop: &Stop) -> Result<Option<()>> {
    let mut file = io::BufReader::with_capacity(1 << 20, fs::File::open(from).map_err(Error::Disk)?);
    let size = file.get_ref().metadata().map_err(Error::Disk)?.len();
    let failed = RefCell::new(None);
    let note = |e: Error| -> Option<()> {
        *failed.borrow_mut() = Some(e);
        None
    };
    let mut at = 0;
    let mut read = |from: u64, b: &mut [u8]| {
        // A short way keeps the buffer.
        let moved = if from == at { Ok(0) } else { file.seek(SeekFrom::Start(from)) };
        at = from + b.len() as u64;
        moved.and_then(|_| file.read_exact(b)).ok()
    };
    let mut open: Option<fs::File> = None;
    let done = libcab::stream::unpack(size, &mut read, &mut |f, data| {
        if let Err(e) = stop.check() {
            return note(e);
        }
        let step = if data.is_empty() {
            let path = to.join(&f.name);
            fs::create_dir_all(path.parent().unwrap_or(to)).and_then(|_| fs::File::create(path)).map(|f| open = Some(f))
        } else {
            open.as_mut().map_or(Ok(()), |f| f.write_all(data))
        };
        step.map_or_else(|e| note(Error::Disk(e)), Some)
    });
    match failed.into_inner() {
        Some(e) => Err(e),
        None => Ok(done),
    }
}

/// The first of these offers that has a driver for the card. One for another
/// processor looks the same in the catalog.
pub fn first(cache: &Path, card: &Card, offers: &[Entry], stop: &Stop, progress: &mut dyn FnMut(u64, u64)) -> Result<Option<Ready>> {
    for offer in order(offers, |o| is_kept(cache, card, o)) {
        if let Some(found) = get(cache, card, offer, stop, progress)? {
            return Ok(Some(found));
        }
    }
    Ok(None)
}
/// One that is here already comes first: to try another one removes it.
fn order(offers: &[Entry], kept: impl Fn(&Entry) -> bool) -> Vec<&Entry> {
    let mut all: Vec<&Entry> = offers.iter().collect();
    all.sort_by_key(|o| !kept(o));
    all
}
/// The driver of an offer, from the cache or from Microsoft. None if the archive
/// has no driver that anyOS can use for this card.
pub fn get(cache: &Path, card: &Card, offer: &Entry, stop: &Stop, progress: &mut dyn FnMut(u64, u64)) -> Result<Option<Ready>> {
    let root = folder(cache, card);
    let files = root.join("files");
    let ready = |from: Unpacked| pick(&from, card).map(|package| Ready { card: *card, package, from });
    if is_kept(cache, card, offer) {
        if let Some(found) = Unpacked::open(&files).ok().and_then(ready) {
            return Ok(Some(found));
        }
    }
    let disk = Error::Disk;
    fs::create_dir_all(&root).map_err(disk)?;
    // Only one version is kept. An interrupted download of this one goes on.
    let part = root.join(format!("{}.part", offer.id));
    for e in fs::read_dir(&root).map_err(disk)?.flatten().filter(|e| e.path() != part) {
        let gone = if e.path().is_dir() { fs::remove_dir_all(e.path()) } else { fs::remove_file(e.path()) };
        gone.map_err(disk)?;
    }
    // Not after two gigabytes of download
    let begun = fs::metadata(&part).map_or(0, |m| m.len());
    if job::space(&root).is_some_and(|free| free < space(offer).saturating_sub(begun)) {
        return Err(disk(io::ErrorKind::StorageFull.into()));
    }
    let archive = archive(stop, offer)?;
    let (_, size, _) = net::look(&archive.url, stop)?;
    net::file(&archive.url, &part, size, stop, progress)?;
    if net::digest(&part, stop, &mut |_, _| {})? != archive.sha256 {
        fs::remove_file(&part).map_err(disk)?;
        return Err(Error::Damaged);
    }
    fs::create_dir_all(&files).map_err(disk)?;
    let whole = unpack(&part, &files, stop)?;
    fs::remove_file(&part).map_err(disk)?;
    let found = whole.and_then(|_| Unpacked::open(&files).ok()).and_then(ready);
    if found.is_some() {
        fs::write(root.join(NOTE), &offer.id).map_err(disk)?;
    } else {
        let _ = fs::remove_dir_all(&root);
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_kept_driver_is_not_loaded_again() {
        let offer = |id: &str| Entry { id: id.into(), title: String::new(), system: 0, date: 0, bytes: 1, version: String::new() };
        let all = [offer("a"), offer("b"), offer("c")];
        let ids = |kept: &str| order(&all, |o| o.id == kept).iter().map(|o| o.id.clone()).collect::<String>();
        assert_eq!((ids("b"), ids("")), ("bac".into(), "abc".into()));
    }
}
