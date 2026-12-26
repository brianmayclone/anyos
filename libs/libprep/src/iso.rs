//! Add files to an ISO 9660 image without moving what is there. The boot
//! loaders find the kernel and the EFI partition by their position, so new data
//! and changed folders go behind the end and only a few references change.
use alloc::{collections::BTreeMap, string::String, vec, vec::Vec};

/// The file with the image
pub trait Disk {
    type Error;
    fn size(&mut self) -> Result<u64, Self::Error>;
    fn read_at(&mut self, at: u64, b: &mut [u8]) -> Result<(), Self::Error>;
    fn write_at(&mut self, at: u64, b: &[u8]) -> Result<(), Self::Error>;
    fn flush(&mut self) -> Result<(), Self::Error>;
    /// The image cannot take the files.
    fn bad(why: &'static str) -> Self::Error;
}
type Result<T, E = &'static str> = core::result::Result<T, E>;

const BLOCK: usize = 2048;
/// Folders of an image, more than any real one has
const FOLDERS: usize = 20_000;

fn le(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}
/// Numbers are stored in both byte orders.
fn put(b: &mut [u8], at: usize, n: u32) {
    b[at..at + 4].copy_from_slice(&n.to_le_bytes());
    b[at + 4..at + 8].copy_from_slice(&n.to_be_bytes());
}
fn blocks(bytes: usize) -> u32 {
    bytes.div_ceil(BLOCK) as u32
}

struct Folder {
    /// As stored, empty for the root
    name: Vec<u8>,
    parent: usize,
    lba: u32,
    bytes: u32,
    /// Records without the first two
    records: Vec<Vec<u8>>,
    changed: bool,
}

fn record(name: &[u8], lba: u32, bytes: u32, folder: bool) -> Vec<u8> {
    let mut r = vec![0u8; (33 + name.len() + 1) & !1];
    r[0] = r.len() as u8;
    put(&mut r, 2, lba);
    put(&mut r, 10, bytes);
    // 1 January 2026. The same input gives the same image.
    r[18..21].copy_from_slice(&[126, 1, 1]);
    r[25] = if folder { 2 } else { 0 };
    r[28] = 1;
    r[31] = 1;
    r[32] = name.len() as u8;
    r[33..33 + name.len()].copy_from_slice(name);
    r
}
fn name(r: &[u8]) -> &[u8] {
    &r[33..33 + r[32] as usize]
}
/// Name without version and final dot, for comparing
fn key(stored: &[u8]) -> Vec<u8> {
    let end = stored.iter().position(|c| *c == b';').unwrap_or(stored.len());
    let mut key = stored[..end].to_ascii_uppercase();
    if key.last() == Some(&b'.') {
        key.pop();
    }
    key
}
fn stored(name: &str, folder: bool) -> Result<Vec<u8>> {
    let fine = |c: u8| c.is_ascii_graphic() && !b"/\\;:*?\"<>|".contains(&c);
    if name.is_empty() || name.len() > 60 || name.starts_with('.') || !name.bytes().all(fine) {
        return Err("name does not fit into the image");
    }
    let mut s = name.to_ascii_uppercase().into_bytes();
    if !folder {
        s.extend_from_slice(if s.contains(&b'.') { b";1" } else { b".;1" });
    }
    Ok(s)
}
/// Bytes of a folder. No record crosses the border of a block.
fn extent(own: (u32, u32), parent: (u32, u32), records: &[Vec<u8>]) -> Vec<u8> {
    let first = [record(&[0], own.0, own.1, true), record(&[1], parent.0, parent.1, true)];
    let mut out: Vec<u8> = Vec::new();
    for r in first.iter().chain(records) {
        if out.len() % BLOCK + r.len() > BLOCK {
            out.resize(out.len().next_multiple_of(BLOCK), 0);
        }
        out.extend_from_slice(r);
    }
    out.resize(out.len().next_multiple_of(BLOCK), 0);
    out
}

struct Image<'a, D> {
    file: &'a mut D,
    end: u32,
    folders: Vec<Folder>,
}
impl<D: Disk> Image<'_, D> {
    fn read(&mut self, lba: u32, bytes: usize) -> Result<Vec<u8>, D::Error> {
        if u64::from(lba) + u64::from(blocks(bytes)) > u64::from(self.end) {
            return Err(D::bad("damaged image"));
        }
        let mut b = vec![0; bytes];
        self.file.read_at(u64::from(lba) * BLOCK as u64, &mut b)?;
        Ok(b)
    }
    fn write(&mut self, lba: u32, b: &[u8]) -> Result<(), D::Error> {
        let at = u64::from(lba) * BLOCK as u64;
        self.file.write_at(at, b)?;
        let rest = b.len().next_multiple_of(BLOCK) - b.len();
        self.file.write_at(at + b.len() as u64, &[0; BLOCK][..rest])
    }
    /// Take space at the end.
    fn take(&mut self, bytes: usize) -> Result<u32, D::Error> {
        let at = self.end;
        self.end = at.checked_add(blocks(bytes).max(1)).ok_or_else(|| D::bad("image too large"))?;
        Ok(at)
    }
    /// Read all folders, parents before their children.
    fn load(&mut self, lba: u32, bytes: u32) -> Result<(), D::Error> {
        let root = Folder { name: Vec::new(), parent: 0, lba, bytes, records: Vec::new(), changed: false };
        self.folders.push(root);
        let mut at = 0;
        while at < self.folders.len() {
            let (lba, bytes) = (self.folders[at].lba, self.folders[at].bytes);
            if bytes > 16 << 20 || self.folders.len() > FOLDERS {
                return Err(D::bad("damaged image"));
            }
            let b = self.read(lba, bytes as usize)?;
            let mut pos = 0;
            let mut n = 0;
            while pos < b.len() {
                let len = b[pos] as usize;
                if len == 0 {
                    pos = (pos + 1).next_multiple_of(BLOCK);
                    continue;
                }
                let r = b.get(pos..pos + len).filter(|r| len >= 34 && 33 + r[32] as usize <= len);
                let r = r.ok_or_else(|| D::bad("damaged image"))?;
                pos += len;
                n += 1;
                if n <= 2 {
                    continue;
                }
                if r[25] & 2 != 0 {
                    let (name, lba, bytes) = (name(r).to_vec(), le(r, 2), le(r, 10));
                    self.folders.push(Folder { name, parent: at, lba, bytes, records: Vec::new(), changed: false });
                }
                self.folders[at].records.push(r.to_vec());
            }
            at += 1;
        }
        Ok(())
    }
    /// Find a folder or make it.
    fn folder(&mut self, parent: usize, wanted: &str) -> Result<usize, D::Error> {
        let stored = stored(wanted, true).map_err(D::bad)?;
        let known = |(i, f): (usize, &Folder)| (i != 0 && f.parent == parent && key(&f.name) == key(&stored)).then_some(i);
        if let Some(i) = self.folders.iter().enumerate().find_map(known) {
            return Ok(i);
        }
        if self.folders[parent].records.iter().any(|r| key(name(r)) == key(&stored)) {
            return Err(D::bad("a file has the name of a folder"));
        }
        self.folders[parent].records.push(record(&stored, 0, 0, true));
        self.folders[parent].changed = true;
        self.folders.push(Folder { name: stored, parent, lba: 0, bytes: 0, records: Vec::new(), changed: true });
        Ok(self.folders.len() - 1)
    }
}

/// Put files into the image, replacing those of the same name.
pub fn add<D: Disk>(file: &mut D, files: &BTreeMap<String, Vec<u8>>) -> Result<(), D::Error> {
    add_each(file, files.keys(), &mut |path| Ok(files[path].clone()))
}
/// The same with files that are loaded one after another. `paths` are sorted.
pub fn add_each<'a, D: Disk>(
    file: &mut D,
    paths: impl Iterator<Item = &'a String>,
    load: &mut dyn FnMut(&str) -> Result<Vec<u8>, D::Error>,
) -> Result<(), D::Error> {
    let size = file.size()?;
    let end = u32::try_from(size / BLOCK as u64).map_err(|_| D::bad("image too large"))?;
    let mut image = Image { file, end, folders: Vec::new() };
    let mut volume = image.read(16, BLOCK)?;
    let known = volume[..7] == *b"\x01CD001\x01" && le(&volume, 128) & 0xffff == BLOCK as u32;
    if !known || size % BLOCK as u64 != 0 || le(&volume, 80) != end {
        return Err(D::bad("no complete ISO 9660 image"));
    }
    image.load(le(&volume, 158), le(&volume, 166))?;
    for path in paths {
        let data = load(path)?;
        let mut parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
        let last = stored(parts.pop().unwrap_or(""), false).map_err(D::bad)?;
        let mut at = 0;
        for part in parts {
            at = image.folder(at, part)?;
        }
        let bytes = u32::try_from(data.len()).map_err(|_| D::bad("file too large"))?;
        let lba = image.take(data.len())?;
        image.write(lba, &data)?;
        let folder = &mut image.folders[at];
        if folder.records.iter().any(|r| key(name(r)) == key(&last) && r[25] & 2 != 0) {
            return Err(D::bad("a folder has the name of a file"));
        }
        folder.records.retain(|r| key(name(r)) != key(&last));
        folder.records.push(record(&last, lba, bytes, false));
        folder.changed = true;
    }
    // Changed folders get a new place. The sizes do not depend on positions.
    for i in 0..image.folders.len() {
        if image.folders[i].changed {
            let bytes = extent((0, 0), (0, 0), &image.folders[i].records).len();
            let lba = image.take(bytes)?;
            (image.folders[i].lba, image.folders[i].bytes) = (lba, bytes as u32);
        }
    }
    let place: Vec<_> = image.folders.iter().map(|f| (f.lba, f.bytes)).collect();
    for i in 0..image.folders.len() {
        let (own, parent) = (place[i], image.folders[i].parent);
        // A folder also names its parent and its children.
        let mut touched = image.folders[i].changed || image.folders[parent].changed;
        let children: Vec<_> = (1..place.len())
            .filter(|c| image.folders[*c].parent == i && image.folders[*c].changed)
            .collect();
        for c in children {
            let wanted = image.folders[c].name.clone();
            let records = &mut image.folders[i].records;
            let r = records.iter_mut().find(|r| r[25] & 2 != 0 && name(r) == wanted);
            let r = r.ok_or_else(|| D::bad("damaged image"))?;
            put(r, 2, place[c].0);
            put(r, 10, place[c].1);
            touched = true;
        }
        if touched {
            let b = extent(own, place[parent], &image.folders[i].records);
            if b.len() != own.1 as usize {
                return Err(D::bad("unexpected folder size"));
            }
            image.write(own.0, &b)?;
        }
    }
    // Path tables: by depth, then by parent, then by name
    let mut order = vec![0usize];
    let mut at = 0;
    while at < order.len() {
        let mut next: Vec<_> = (1..place.len()).filter(|c| image.folders[*c].parent == order[at]).collect();
        next.sort_by(|a, b| image.folders[*a].name.cmp(&image.folders[*b].name));
        order.extend(next);
        at += 1;
    }
    let mut number = vec![0u16; place.len()];
    for (n, i) in order.iter().enumerate() {
        number[*i] = u16::try_from(n + 1).map_err(|_| D::bad("too many folders"))?;
    }
    let (mut small, mut big) = (Vec::new(), Vec::new());
    for i in &order {
        let f = &image.folders[*i];
        let name: &[u8] = if *i == 0 { &[0] } else { &f.name };
        for (table, lba, up) in [
            (&mut small, f.lba.to_le_bytes(), number[f.parent].to_le_bytes()),
            (&mut big, f.lba.to_be_bytes(), number[f.parent].to_be_bytes()),
        ] {
            table.extend_from_slice(&[name.len() as u8, 0]);
            table.extend_from_slice(&lba);
            table.extend_from_slice(&up);
            table.extend_from_slice(name);
            if name.len() % 2 == 1 {
                table.push(0);
            }
        }
    }
    let (first, second) = (image.take(small.len())?, image.take(big.len())?);
    image.write(first, &small)?;
    image.write(second, &big)?;
    put(&mut volume, 132, small.len() as u32);
    volume[140..144].copy_from_slice(&first.to_le_bytes());
    volume[144..148].fill(0);
    volume[148..152].copy_from_slice(&second.to_be_bytes());
    volume[152..156].fill(0);
    put(&mut volume, 158, place[0].0);
    put(&mut volume, 166, place[0].1);
    let end = image.end;
    put(&mut volume, 80, end);
    // Last, so that an interrupted run leaves the old state readable
    image.write(16, &volume)?;
    image.file.flush()
}
