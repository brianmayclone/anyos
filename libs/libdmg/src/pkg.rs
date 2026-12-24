//! Installer packages (`.pkg`) as a [`Volume`] of the files they would install.
//!
//! The scripts of a package are never unpacked and never run. [`Package`] only
//! tells that there are some.
use crate::codec::{bzip2, xz};
use crate::read::{be64, load, Error, Result, Source};
use crate::volume::{node, Data, Extent, Kind, Record, Volume, MAX_RECORDS};
use crate::xar::{Archive, Entry};
use crate::xml;
use alloc::{boxed::Box, collections::BTreeMap, format, string::String, vec, vec::Vec};
use libzip::gzip::GzipReader;

/// Room for unpacked files, empty at first and freed when it is dropped.
pub trait Scratch: Source {
    fn append(&mut self, data: &[u8]) -> Result<()>;
}
impl Scratch for Vec<u8> {
    fn append(&mut self, data: &[u8]) -> Result<()> {
        self.extend_from_slice(data);
        Ok(())
    }
}

pub struct Package {
    pub volume: Volume,
    /// The package wants to run programs during the installation.
    pub scripts: bool,
}

/// Compressed data of the common kind has to be in memory as a whole.
const PACKED: u64 = 1 << 30;
const CHUNK: usize = 256 << 20;
const BAD: Error = Error::Damaged("files of the package");

/// `step` hears how many bytes were read, twice for each, and may end it.
pub fn open<S: Scratch + 'static>(archive: &Archive, mut scratch: S, step: &mut dyn FnMut(u64) -> Result<()>) -> Result<Package> {
    let mut tree = Tree { records: Vec::new(), known: BTreeMap::new() };
    let mut scripts = false;
    let mut parts = 0;
    for info in archive.entries.iter().filter(|e| e.path == "PackageInfo" || e.path.ends_with("/PackageInfo")) {
        let folder = &info.path[..info.path.len() - "PackageInfo".len()];
        let head = xml::parse(&archive.content(info, 16 << 20)?)?;
        scripts |= head.child("scripts").is_some_and(|s| !s.children.is_empty()) || archive.find(&format!("{folder}Scripts")).is_some();
        parts += 1;
        let Some(payload) = archive.find(&format!("{folder}Payload")) else { continue };
        archive.verify(payload, step)?;
        let start = scratch.len();
        unpack(archive, payload, &mut scratch, step)?;
        tree.cpio(&scratch, start, head.attribute("install-location").unwrap_or("/"))?;
    }
    if parts == 0 {
        return Err(Error::Unsupported("a package without a list of its parts"));
    }
    Ok(Package { volume: Volume::build(String::new(), Box::new(scratch), 0, tree.records)?, scripts })
}

fn unpack(archive: &Archive, payload: &Entry, out: &mut dyn Scratch, step: &mut dyn FnMut(u64) -> Result<()>) -> Result<()> {
    let data = archive.plain(payload)?;
    let mut magic = [0; 6];
    if data.len() < 6 {
        return if data.is_empty() { Ok(()) } else { Err(BAD) };
    }
    data.read_at(0, &mut magic)?;
    if magic.starts_with(b"pbzx") {
        // Chunks with their unpacked and packed size, each compressed on its own.
        let mut at = 12;
        while at < data.len() {
            let head = load(&data, at, 16, 16)?;
            let (size, len) = (be64(&head, 0)?, be64(&head, 8)?);
            if size > CHUNK as u64 {
                return Err(BAD);
            }
            let chunk = load(&data, at + 16, len, CHUNK as u64)?;
            if chunk.starts_with(b"\xfd7zXZ\0") { out.append(&xz(&chunk, size as usize)?)? } else { out.append(&chunk)? }
            at += 16 + len;
            step(16 + len)?;
        }
    } else if magic.starts_with(&[0x1f, 0x8b]) {
        if data.len() > PACKED {
            return Err(Error::Unsupported("a package of this size"));
        }
        let packed = load(&data, 0, data.len(), PACKED)?;
        let mut reader = GzipReader::new(&packed).ok_or(BAD)?;
        loop {
            let piece = reader.take(1 << 20).ok_or(BAD)?;
            if piece.is_empty() {
                break;
            }
            out.append(piece)?;
            step(0)?;
        }
        step(data.len())?;
    } else if magic.starts_with(b"BZh") {
        out.append(&bzip2::decode(&load(&data, 0, data.len(), CHUNK as u64)?, 2 * CHUNK)?)?;
        step(data.len())?;
    } else if magic.starts_with(b"07070") {
        let mut at = 0;
        while at < data.len() {
            let n = (data.len() - at).min(1 << 20);
            out.append(&load(&data, at, n, n)?)?;
            at += n;
            step(n)?;
        }
    } else if matches!(&magic[..4], b"AA01" | b"YAA1") || magic.starts_with(b"pbz") {
        return Err(Error::Unsupported("the newer archive format of this package"));
    } else {
        return Err(Error::Unsupported("the archive format of this package"));
    }
    Ok(())
}

struct Tree {
    records: Vec<Record>,
    /// Number of the record plus one, by path. The top folder has the number 0.
    known: BTreeMap<String, u64>,
}

/// Parts of a path without empty ones and dots.
fn parts(path: &str) -> Result<Vec<&str>> {
    let list: Vec<&str> = path.split('/').filter(|p| !matches!(*p, "" | ".")).collect();
    if list.contains(&"..") || list.len() > 128 { Err(BAD) } else { Ok(list) }
}

impl Tree {
    /// Adds an entry, and the folders above that no part of the package has named.
    fn put(&mut self, path: &[&str], kind: Kind) -> Result<Option<usize>> {
        let (mut parent, mut name) = (0, String::new());
        for (depth, part) in path.iter().enumerate() {
            if depth != 0 {
                name.push('/');
            }
            name.push_str(part);
            let last = depth + 1 == path.len();
            let kind = if last { kind } else { Kind::Folder };
            if let Some(&id) = self.known.get(&name) {
                let old = &mut self.records[id as usize - 1].node;
                if last && kind != Kind::Folder && old.kind != Kind::Folder {
                    // A later part replaces the file of an earlier one.
                    *old = node((*part).into(), kind);
                } else if old.kind != kind {
                    return Err(Error::Damaged("a file in place of a folder"));
                }
                parent = id;
                continue;
            }
            if self.records.len() >= MAX_RECORDS {
                return Err(Error::Damaged("too many files"));
            }
            self.records.push(Record { parent, id: self.records.len() as u64 + 1, node: node((*part).into(), kind) });
            parent = self.records.len() as u64;
            self.known.insert(name.clone(), parent);
        }
        Ok((parent as usize).checked_sub(1))
    }

    /// Reads the list of files that begins at `at`, for a folder `place`.
    fn cpio(&mut self, data: &dyn Source, mut at: u64, place: &str) -> Result<()> {
        let place = parts(place)?;
        self.put(&place, Kind::Folder)?;
        if at == data.len() {
            return Ok(());
        }
        // Content of files with several names, which may come with one of them only.
        let mut shared: BTreeMap<(u64, u64), Vec<usize>> = BTreeMap::new();
        loop {
            let magic = load(data, at, 6, 6)?;
            // Octal digits, or hexadecimal ones with the names padded.
            let (size, base) = match &magic[..] {
                b"070707" => (76, 8),
                b"070701" | b"070702" => (110, 16),
                _ => return Err(BAD),
            };
            let head = load(data, at, size, 110)?;
            let field = |from: usize, len: usize| {
                let text = core::str::from_utf8(&head[from..from + len]).map_err(|_| BAD)?;
                u64::from_str_radix(text, base).map_err(|_| BAD)
            };
            let hexadecimal = base == 16;
            let (device, number, mode, links, time, name_len, len) = if hexadecimal {
                (field(62, 8)? << 32 | field(70, 8)?, field(6, 8)?, field(14, 8)?, field(38, 8)?, field(46, 8)?, field(94, 8)?, field(54, 8)?)
            } else {
                (field(6, 6)?, field(12, 6)?, field(18, 6)?, field(36, 6)?, field(48, 11)?, field(59, 6)?, field(65, 11)?)
            };
            let pad = |n: u64| if hexadecimal { n.next_multiple_of(4) } else { n };
            let name = load(data, at + size, name_len, 4096)?;
            let name = core::str::from_utf8(name.strip_suffix(&[0]).ok_or(BAD)?).map_err(|_| BAD)?;
            let from = pad(at + size + name_len);
            let next = pad(from.checked_add(len).ok_or(BAD)?);
            if name == "TRAILER!!!" {
                return Ok(());
            }
            if from + len > data.len() {
                return Err(Error::Truncated);
            }
            at = next;
            let kind = match mode & 0o170000 {
                0o040000 => Kind::Folder,
                0o100000 => Kind::File,
                0o120000 => Kind::Link,
                _ => return Err(Error::Unsupported("a device file in the package")),
            };
            let own = parts(name)?;
            // Extended attributes travel beside the file, in a file of their own.
            if kind == Kind::File && own.last().is_some_and(|n| n.starts_with("._")) && len >= 4 && load(data, from, 4, 4)? == [0, 5, 0x16, 7] {
                continue;
            }
            let path: Vec<&str> = place.iter().copied().chain(own).collect();
            let Some(index) = self.put(&path, kind)? else { continue };
            let node = &mut self.records[index].node;
            (node.mode, node.modified) = (mode as u16 & 0o777, time as i64);
            if kind == Kind::Folder {
                continue;
            }
            let content = |node: &mut crate::volume::Node| {
                node.size = len;
                node.data = Data::Extents(vec![Extent { at: 0, disk: from, len }]);
            };
            content(node);
            if links > 1 && kind == Kind::File {
                let group = shared.entry((device, number)).or_default();
                if len != 0 {
                    for &other in group.iter() {
                        let other = &mut self.records[other].node;
                        if other.size == 0 {
                            content(other);
                        }
                    }
                } else if let Some(Data::Extents(e)) = group.last().map(|&g| &self.records[g].node.data) {
                    let (e, size) = (e.clone(), self.records[*group.last().unwrap()].node.size);
                    (self.records[index].node.data, self.records[index].node.size) = (Data::Extents(e), size);
                }
                group.push(index);
            }
        }
    }
}

/// A file inside a volume, such as a package on a disk image.
pub struct Inside {
    pub volume: Volume,
    pub node: usize,
}
impl Source for Inside {
    fn len(&self) -> u64 {
        self.volume.nodes[self.node].size
    }
    fn read_at(&self, at: u64, buf: &mut [u8]) -> Result<()> {
        self.volume.read(self.node, at, buf)
    }
}
