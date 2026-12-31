//! Payloads next to the package, in external cabinets or uncompressed.
//! Nothing is staged. A file is decoded straight to its destination within
//! the transaction and has to match the size and hash from the package.
//! The product keeps a digest per file for queries, repair and removal, as
//! its original media may be gone by then.
use super::{
    checksum, file_hashes, long, matches_file_hash, media,
    sequence::identifier,
    stream::block,
    target_name,
    transaction::{check, Input, IO, ROLLBACK},
    word, Streams,
};
use alloc::{
    collections::BTreeMap,
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};
use anyos_std::{crypto::Md5, fs};
use core::cell::RefCell;
#[cfg(not(test))]
use libtls::crypto::sha256::Sha256;
#[cfg(test)]
use super::sha256::Sha256;

/// Read-only access below the directory of the package.
pub(crate) trait Source {
    fn size(&self, path: &str) -> Option<usize>;
    fn read(&self, path: &str, at: usize, out: &mut [u8]) -> Option<()>;
}

/// What the transaction needs to know about a file outside the package.
pub(crate) trait Files {
    fn create(&self, id: &str, path: &str) -> Result<(), &'static str>;
    fn matches(&self, id: &str, path: &str) -> bool;
    fn hash(&self, id: &str) -> Option<[u8; 16]>;
    /// Cabinet entries already decoded in memory, including mixed media.
    fn memory(&self, id: &str) -> Option<&Vec<u8>>;
    /// The whole file, checked like a created one.
    fn load(&self, id: &str) -> Option<Vec<u8>>;
    /// The unchanged file of an installed product, by its path on the drive.
    fn installed(&self, id: &str, path: &str) -> Option<Vec<u8>>;
    fn manifest(&self) -> Vec<u8>;
}

struct Folder {
    start: usize,
    blocks: usize,
    method: usize,
}

struct Cabinet {
    path: String,
    size: usize,
    folders: Vec<Folder>,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Place {
    Packed { cabinet: usize, folder: usize, offset: usize },
    Loose(String),
    /// Unpacked at once, from a stream of the package or an LZX cabinet.
    Memory,
    /// Known only by the digest of an earlier installation.
    Installed,
}

struct Item {
    place: Place,
    len: usize,
    hash: Option<[u8; 16]>,
}

// Position within one folder. Files usually follow each other.
struct Cursor {
    cabinet: usize,
    folder: usize,
    block: usize,
    at: usize,
    offset: usize,
    ready: usize,
    history: Vec<u8>,
}

pub(crate) struct Payload<S> {
    source: Option<S>,
    cabinets: Vec<Cabinet>,
    items: BTreeMap<String, Item>,
    memory: BTreeMap<String, Vec<u8>>,
    digests: RefCell<BTreeMap<String, [u8; 32]>>,
    /// The drive that holds an installed product.
    drive: String,
    cursor: RefCell<Option<Cursor>>,
}

fn cabinet(source: &impl Source, path: &str) -> Option<(Cabinet, Vec<(usize, usize, usize, String)>)> {
    let size = source.size(path)?;
    let mut head = [0; 36];
    source.read(path, 0, &mut head)?;
    let folders = word(&head, 26)?;
    let rows = word(&head, 28)?;
    let flags = word(&head, 30)?;
    // A cabinet that continues in another one has flag 1 or 2.
    if &head[..4] != b"MSCF" || long(&head, 8)? > size || folders == 0 || flags & !4 != 0 {
        return None;
    }
    let mut at = 36;
    let (mut per_folder, mut per_block) = (0, 0);
    if flags & 4 != 0 {
        let mut reserve = [0; 4];
        source.read(path, at, &mut reserve)?;
        per_folder = reserve[2] as usize;
        per_block = reserve[3] as usize;
        at += 4 + word(&reserve, 0)?;
    }
    if per_block != 0 {
        return None;
    }
    let mut data = vec![0; folders * (8 + per_folder)];
    source.read(path, at, &mut data)?;
    let mut list = Vec::with_capacity(folders);
    for row in data.chunks_exact(8 + per_folder) {
        let method = word(row, 6)?;
        if !matches!(method, 0 | 1) {
            return None;
        }
        list.push(Folder { start: long(row, 0)?, blocks: word(row, 4)?, method });
    }
    let first = long(&head, 16)?;
    let table = list.iter().map(|f| f.start).min()?.checked_sub(first)?;
    if table > rows * (16 + 257) + 4096 || table > size {
        return None;
    }
    let mut files = vec![0; table];
    source.read(path, first, &mut files)?;
    let mut rest = files.as_slice();
    let mut entries = Vec::with_capacity(rows);
    for _ in 0..rows {
        let (len, offset, folder) = (long(rest, 0)?, long(rest, 4)?, word(rest, 8)?);
        rest = rest.get(16..)?;
        let end = rest.iter().position(|&b| b == 0)?;
        let id = core::str::from_utf8(&rest[..end]).ok()?;
        if folder >= folders {
            return None;
        }
        entries.push((folder, offset, len, id.to_string()));
        rest = &rest[end + 1..];
    }
    Some((Cabinet { path: path.into(), size, folders: list }, entries))
}

// LZX needs its whole window. Such cabinets are unpacked in memory.
fn lzx(source: &impl Source, path: &str) -> Option<bool> {
    let mut head = [0; 44];
    source.read(path, 0, &mut head)?;
    let mut at = 36;
    if word(&head, 30)? & 4 != 0 {
        at += 4 + word(&head, 36)?;
    }
    let mut method = [0; 2];
    source.read(path, at + 6, &mut method)?;
    Some(method[0] & 15 == 3)
}

// The source layout follows the second part of DefaultDir.
fn source_dir<'a>(tree: &BTreeMap<&'a str, (&'a str, &'a str)>, mut id: &'a str) -> Option<String> {
    let mut parts = Vec::new();
    for _ in 0..32 {
        let &(parent, name) = tree.get(id)?;
        if parent.is_empty() || parent == id {
            parts.reverse();
            return Some(parts.join("/"));
        }
        let name = name.split_once(':').map_or(name, |(_, source)| source);
        if name != "." {
            parts.push(target_name(name, true)?);
        }
        id = parent;
    }
    None
}

impl<S: Source> Payload<S> {
    /// Locate every File row on the media. Reads cabinet directories only.
    pub fn open(db: &Streams, pool: &[&str], source: S) -> Option<Self> {
        let media = media::table(db, pool)?;
        let mut cabinets = Vec::new();
        let mut packed = BTreeMap::new();
        let mut memory = BTreeMap::new();
        for (i, medium) in media.iter().enumerate() {
            if medium.cabinet.is_empty() {
                continue;
            }
            let stream = medium.cabinet.strip_prefix('#');
            if stream.is_none() && !super::safe(&medium.cabinet.replace('~', "_")) {
                return None;
            }
            let mut bytes = Vec::new();
            let whole = match stream {
                Some(name) => Some(db.get(name)?),
                None if lzx(&source, medium.cabinet)? => {
                    let size = source.size(medium.cabinet).filter(|&n| n <= 64 * 1024 * 1024)?;
                    bytes.resize(size, 0);
                    source.read(medium.cabinet, 0, &mut bytes)?;
                    Some(&bytes)
                }
                None => None,
            };
            if let Some(whole) = whole {
                for (id, data) in super::cabinet(whole)? {
                    if packed.insert(id.to_string(), (i, Place::Memory, data.len())).is_some() {
                        return None;
                    }
                    memory.insert(id.to_string(), data);
                }
                continue;
            }
            let (cab, entries) = cabinet(&source, medium.cabinet)?;
            for (folder, offset, len, id) in entries {
                let place = Place::Packed { cabinet: cabinets.len(), folder, offset };
                if packed.insert(id, (i, place, len)).is_some() {
                    return None;
                }
            }
            cabinets.push(cab);
        }
        let mut items = BTreeMap::new();
        rows(db, pool, |id, file, dir, tree, len, sequence, hash| {
            let medium = media.iter().position(|m| sequence <= m.last)?;
            let place = if media[medium].cabinet.is_empty() {
                let parent = source_dir(tree, dir)?;
                let mut names = [target_name(file, false)?, file.split('|').next()?].into_iter();
                Place::Loose(names.find_map(|name| {
                    let path = if parent.is_empty() {
                        name.into()
                    } else {
                        format!("{parent}/{name}")
                    };
                    (source.size(&path) == Some(len)).then_some(path)
                })?)
            } else {
                // The table can list files that no installation needs, such as the
                // setup program itself. Their cabinet leaves them out.
                let Some((found, place, size)) = packed.remove(id) else { return Some(()) };
                (found == medium && size == len).then_some(place)?
            };
            items.insert(id.into(), Item { place, len, hash }).is_none().then_some(())
        })?;
        packed.is_empty().then_some(Self {
            source: Some(source),
            cabinets,
            items,
            memory,
            digests: RefCell::default(),
            drive: String::new(),
            cursor: RefCell::default(),
        })
    }

    /// Describe an installed product from its digests, without any media.
    pub fn installed(db: &Streams, pool: &[&str], manifest: &[u8], drive: &str) -> Option<Self> {
        let mut digests = BTreeMap::new();
        for line in core::str::from_utf8(manifest).ok()?.lines() {
            let (hex, id) = line.split_once(' ')?;
            if hex.len() != 64 || !hex.is_ascii() {
                return None;
            }
            let mut digest = [0; 32];
            for (byte, pair) in digest.iter_mut().zip(hex.as_bytes().chunks_exact(2)) {
                *byte = u8::from_str_radix(core::str::from_utf8(pair).ok()?, 16).ok()?;
            }
            digests.insert(id.into(), digest).is_none().then_some(())?;
        }
        let mut items = BTreeMap::new();
        rows(db, pool, |id, _, _, _, len, _, hash| {
            let item = Item { place: Place::Installed, len, hash };
            items.insert(id.into(), item).is_none().then_some(())
        })?;
        Some(Self {
            source: None,
            cabinets: Vec::new(),
            items,
            memory: BTreeMap::new(),
            digests: RefCell::new(digests),
            drive: drive.into(),
            cursor: RefCell::default(),
        })
    }

    pub fn inputs(&self) -> BTreeMap<String, Input<'_>> {
        self.items
            .iter()
            .map(|(id, item)| (id.clone(), Input::External { id, len: item.len, files: self }))
            .collect()
    }

    /// Sort key that reads every cabinet once from front to back.
    pub fn order(&self, input: &Input) -> Option<impl Ord + '_> {
        match input {
            Input::External { id, .. } => self.items.get(*id).map(|item| &item.place),
            _ => None,
        }
    }

    fn extract(&self, id: &str, mut sink: impl FnMut(&[u8]) -> Option<()>) -> Option<()> {
        let source = self.source.as_ref()?;
        let item = self.items.get(id)?;
        let (cabinet, folder, offset) = match &item.place {
            Place::Installed => return None,
            Place::Memory => return sink(self.memory.get(id)?),
            Place::Loose(path) => {
                let mut chunk = vec![0; item.len.min(65536)];
                let mut at = 0;
                while at < item.len {
                    let n = chunk.len().min(item.len - at);
                    source.read(path, at, &mut chunk[..n])?;
                    sink(&chunk[..n])?;
                    at += n;
                }
                return Some(());
            }
            &Place::Packed { cabinet, folder, offset } => (cabinet, folder, offset),
        };
        let cab = &self.cabinets[cabinet];
        let info = &cab.folders[folder];
        // Take the position out. A failure then leaves none behind.
        let mut cursor = self
            .cursor
            .borrow_mut()
            .take()
            .filter(|c| c.cabinet == cabinet && c.folder == folder && c.offset <= offset)
            .unwrap_or_else(|| Cursor {
                cabinet,
                folder,
                block: 0,
                at: info.start,
                offset: 0,
                ready: 0,
                history: Vec::with_capacity(32768),
            });
        let mut packet = vec![0; 65535 + 8];
        let mut input = Vec::with_capacity(65535 + 32768 + 5);
        let mut left = item.len;
        while left != 0 {
            if cursor.ready == 0 {
                if cursor.block == info.blocks {
                    return None;
                }
                source.read(&cab.path, cursor.at, &mut packet[..8])?;
                let bytes = word(&packet, 4)?;
                let length = word(&packet, 6)?;
                if !(1..=32768).contains(&length)
                    || (cursor.block + 1 < info.blocks && length != 32768)
                    || cursor.at + 8 + bytes > cab.size
                {
                    return None;
                }
                source.read(&cab.path, cursor.at + 8, &mut packet[8..8 + bytes])?;
                let sum = long(&packet, 0)? as u32;
                if sum != 0 && checksum(&packet[4..8 + bytes]) != sum {
                    return None;
                }
                block(info.method, &packet[8..8 + bytes], length, &mut cursor.history, &mut input)?;
                cursor.at += 8 + bytes;
                cursor.block += 1;
                cursor.ready = length;
            }
            let start = cursor.history.len() - cursor.ready;
            // Pass over files that belong to an absent feature.
            let skip = (offset.max(cursor.offset) - cursor.offset).min(cursor.ready);
            let take = if skip != 0 { skip } else { cursor.ready.min(left) };
            if skip == 0 {
                sink(&cursor.history[start..start + take])?;
                left -= take;
            }
            cursor.ready -= take;
            cursor.offset += take;
        }
        *self.cursor.borrow_mut() = Some(cursor);
        Some(())
    }
}

#[allow(clippy::type_complexity)]
fn rows<'a>(
    db: &'a Streams,
    pool: &[&'a str],
    mut visit: impl FnMut(
        &'a str, &'a str, &'a str, &BTreeMap<&'a str, (&'a str, &'a str)>, usize, usize,
        Option<[u8; 16]>,
    ) -> Option<()>,
) -> Option<()> {
    let text = |b: &[u8], i: usize| pool.get(word(b, i)?).copied();
    let dirs = db.get("!Directory")?;
    let n = dirs.len() / 6;
    let mut tree = BTreeMap::new();
    for r in 0..n {
        let row = (text(dirs, 2 * (n + r))?, text(dirs, 2 * (2 * n + r))?);
        tree.insert(text(dirs, 2 * r)?, row);
    }
    let components = db.get("!Component")?;
    let n = components.len() / 12;
    let mut owners = BTreeMap::new();
    for r in 0..n {
        owners.insert(text(components, 2 * r)?, text(components, 2 * (2 * n + r))?);
    }
    let files = db.get("!File")?;
    let sequences = media::sequences(db, pool)?;
    let n = sequences.len();
    let mut hashes = file_hashes(db, pool, n)?;
    for (r, &sequence) in sequences.iter().enumerate() {
        let id = text(files, 2 * r)?;
        let len = long(files, 6 * n + 4 * r)? ^ 0x80000000;
        if !identifier(id) || len > i32::MAX as usize {
            return None;
        }
        let dir = *owners.get(text(files, 2 * (n + r))?)?;
        visit(id, text(files, 2 * (2 * n + r))?, dir, &tree, len, sequence, hashes.remove(id))?;
    }
    hashes.is_empty().then_some(())
}

fn write(fd: u32, mut data: &[u8]) -> Option<()> {
    while !data.is_empty() {
        let n = fs::write(fd, data) as usize;
        if n == 0 || n > data.len() {
            return None;
        }
        data = &data[n..];
    }
    Some(())
}

fn digest(path: &str, len: usize) -> Option<[u8; 32]> {
    if check(path, 0)? != len {
        return None;
    }
    let fd = fs::open(path, 0);
    if fd == u32::MAX {
        return None;
    }
    let mut hash = Sha256::new();
    let mut chunk = vec![0; 65536];
    let mut total = 0;
    loop {
        let n = fs::read(fd, &mut chunk) as usize;
        if n == 0 || n > chunk.len() {
            break;
        }
        hash.update(&chunk[..n]);
        total += n;
    }
    (fs::close(fd) == 0 && total == len).then(|| hash.finalize())
}

impl<S: Source> Files for Payload<S> {
    fn create(&self, id: &str, path: &str) -> Result<(), &'static str> {
        let item = self.items.get(id).ok_or(IO)?;
        if fs::lstat(path, &mut [0; 7]) == 0 {
            return Err(IO);
        }
        let fd = fs::open(path, fs::O_CREATE | fs::O_WRITE);
        if fd == u32::MAX {
            return Err(IO);
        }
        let mut hash = Sha256::new();
        let mut md5 = item.hash.map(|_| Md5::new());
        let done = self.extract(id, |chunk| {
            hash.update(chunk);
            if let Some(md5) = &mut md5 {
                md5.update(chunk);
            }
            write(fd, chunk)
        });
        let valid = match (md5, item.hash) {
            (Some(md5), Some(expected)) => matches_file_hash(item.len, md5.finish(), expected),
            _ => true,
        };
        let sum = hash.finalize();
        // Read the file back, so that a storage error cannot go unnoticed.
        if fs::close(fd) == 0 && done.is_some() && valid && digest(path, item.len) == Some(sum) {
            self.digests.borrow_mut().insert(id.into(), sum);
            return Ok(());
        }
        Err(if fs::unlink(path) == 0 { IO } else { ROLLBACK })
    }

    fn matches(&self, id: &str, path: &str) -> bool {
        let Some(item) = self.items.get(id) else {
            return false;
        };
        let expected = self.digests.borrow().get(id).copied();
        expected.is_some() && digest(path, item.len) == expected
    }

    fn hash(&self, id: &str) -> Option<[u8; 16]> {
        self.items.get(id)?.hash
    }

    fn memory(&self, id: &str) -> Option<&Vec<u8>> {
        self.memory.get(id)
    }

    fn load(&self, id: &str) -> Option<Vec<u8>> {
        let item = self.items.get(id)?;
        let mut data = Vec::with_capacity(item.len);
        self.extract(id, |chunk| {
            data.extend_from_slice(chunk);
            Some(())
        })?;
        if data.len() != item.len {
            return None;
        }
        if let Some(expected) = item.hash {
            let mut md5 = Md5::new();
            md5.update(&data);
            matches_file_hash(item.len, md5.finish(), expected).then_some(())?;
        }
        let mut hash = Sha256::new();
        hash.update(&data);
        self.digests.borrow_mut().insert(id.into(), hash.finalize());
        Some(data)
    }

    fn installed(&self, id: &str, path: &str) -> Option<Vec<u8>> {
        let item = self.items.get(id).filter(|item| item.place == Place::Installed)?;
        let path = format!("{}/{path}", self.drive);
        if check(&path, 0)? != item.len {
            return None;
        }
        let fd = fs::open(&path, 0);
        if fd == u32::MAX {
            return None;
        }
        let mut data = vec![0; item.len];
        let mut at = 0;
        while at < data.len() {
            let n = fs::read(fd, &mut data[at..]) as usize;
            if n == 0 || n > data.len() - at {
                break;
            }
            at += n;
        }
        let mut hash = Sha256::new();
        hash.update(&data);
        let known = self.digests.borrow().get(id) == Some(&hash.finalize());
        (fs::close(fd) == 0 && at == data.len() && known).then_some(data)
    }

    fn manifest(&self) -> Vec<u8> {
        let mut text = String::new();
        for (id, digest) in self.digests.borrow().iter() {
            for byte in digest {
                text.push_str(&format!("{byte:02x}"));
            }
            text.push_str(&format!(" {id}\n"));
        }
        text.into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(BTreeMap<&'static str, Vec<u8>>);
    impl Source for Folder {
        fn size(&self, path: &str) -> Option<usize> {
            self.0.get(path).map(Vec::len)
        }
        fn read(&self, path: &str, at: usize, out: &mut [u8]) -> Option<()> {
            out.copy_from_slice(self.0.get(path)?.get(at..at + out.len())?);
            Some(())
        }
    }

    // One folder, stored, with files of three bytes that follow each other.
    fn cabinet_of(ids: &[&str]) -> Vec<u8> {
        let table: Vec<u8> = ids.iter().enumerate().flat_map(|(i, id)| {
            let mut row = [3u32.to_le_bytes(), (3 * i as u32).to_le_bytes(), [0; 4], [0; 4]].concat();
            row.extend_from_slice(id.as_bytes());
            row.push(0);
            row
        }).collect();
        let data = vec![b'x'; 3 * ids.len()];
        let start = 44 + table.len();
        let mut cab = b"MSCF".to_vec();
        for value in [0, (start + 8 + data.len()) as u32, 0, 44, 0, 0x10103, ids.len() as u32, 0] {
            cab.extend_from_slice(&value.to_le_bytes());
        }
        cab[24..28].copy_from_slice(&[3, 1, 1, 0]);
        cab.extend_from_slice(&(start as u32).to_le_bytes());
        cab.extend_from_slice(&[1, 0, 0, 0]);
        cab.extend_from_slice(&table);
        cab.extend_from_slice(&[0; 4]);
        cab.extend_from_slice(&[data.len() as u8, 0, data.len() as u8, 0]);
        cab.extend_from_slice(&data);
        cab
    }

    // The File table lists `a` and `b`, both of three bytes, in `data.cab`.
    fn package() -> (Streams, Vec<&'static str>) {
        let pool = vec!["", "root", "part", "a", "b", "data.cab", "SourceDir", "File", "Media"];
        let words = |values: &[u16]| values.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>();
        let mut file = words(&[3, 4, 2, 2, 3, 4]);
        file.extend_from_slice(&[0x80000003u32.to_le_bytes(); 2].concat());
        file.extend_from_slice(&words(&[0, 0, 0, 0, 0, 0, 0x8001, 0x8002]));
        // Table, number, name and type of each column. Only the file size has four bytes.
        let columns: Vec<(u16, u16)> = (1..=8).map(|i| (7, i)).chain((1..=6).map(|i| (8, i))).collect();
        let mut catalog: Vec<u16> = columns.iter().map(|c| c.0).collect();
        catalog.extend(columns.iter().map(|c| c.1 | 0x8000));
        catalog.extend(columns.iter().map(|_| 0));
        catalog.extend(columns.iter().map(|&c| if c == (7, 4) { 0x8104 } else { 0x8102 }));
        let db = Streams::from([
            ("!_Columns".into(), words(&catalog)),
            ("!Directory".into(), words(&[1, 0, 6])),
            ("!Component".into(), words(&[2, 0, 1, 0, 0, 0])),
            ("!File".into(), file),
            ("!Media".into(), words(&[0x8001, 0x8002, 0, 5, 0, 0])),
        ]);
        (db, pool)
    }

    #[test]
    fn a_cabinet_can_leave_out_files_but_not_add_any() {
        let (db, pool) = package();
        let open = |ids: &[&str]| {
            let files = BTreeMap::from([("data.cab", cabinet_of(ids))]);
            Payload::open(&db, &pool, Folder(files)).map(|p| p.inputs().into_keys().collect::<Vec<_>>())
        };
        assert_eq!(open(&["a", "b"]), Some(vec!["a".into(), "b".into()]));
        // The setup of Visual C++ 2008 lists its own program files this way.
        assert_eq!(open(&["b"]), Some(vec!["b".into()]));
        assert_eq!(open(&["a", "b", "c"]), None);
    }

    #[test]
    #[ignore = "WXE_TEST_VC2008 points at the unpacked vc_red.msi with vc_red.cab"]
    fn visual_cpp_2008_installs_only_what_its_cabinet_holds() {
        struct Disk(std::path::PathBuf);
        impl Source for Disk {
            fn size(&self, path: &str) -> Option<usize> {
                Some(std::fs::metadata(self.0.join(path)).ok()?.len() as usize)
            }
            fn read(&self, path: &str, at: usize, out: &mut [u8]) -> Option<()> {
                use std::os::unix::fs::FileExt;
                std::fs::File::open(self.0.join(path)).ok()?.read_exact_at(out, at as u64).ok()
            }
        }
        let path = std::path::PathBuf::from(std::env::var("WXE_TEST_VC2008").unwrap());
        let db = super::super::compound::decode(&std::fs::read(&path).unwrap()).unwrap();
        let pool = super::super::strings(&db).unwrap();
        let payload = Payload::open(&db, &pool, Disk(path.parent().unwrap().into())).unwrap();
        let mut options = super::super::options::Options::parse("USING_EXUIH_SILENT=1").unwrap();
        (options.registry, options.deferred, options.immediate, options.unrelated) = (true, true, true, true);
        options.search = super::super::appsearch::query(&db, &options, |_, _, _| Ok(None)).ok();
        let plan = |without: &str| {
            let mut inputs = payload.inputs();
            inputs.remove(without);
            super::super::plan_with(&db, &options, |_| Some(inputs)).map(|p| p.files.len())
        };
        assert_eq!(plan(""), Some(41));
        let runtime = "ul_msvcr90.dll.30729.6161.Microsoft_VC90_CRT_x86.QFE";
        assert_eq!(plan(runtime), None, "a file of a chosen part has to be there");
        // Removal knows the files by their digests and never sees the cabinet.
        let known = Payload::<Disk>::installed(&db, &pool, b"", "/drive").unwrap();
        options.replay = true;
        let removal = super::super::plan_with(&db, &options, |_| Some(known.inputs()));
        assert_eq!(removal.map(|p| p.files.len()), Some(41));
    }
}
