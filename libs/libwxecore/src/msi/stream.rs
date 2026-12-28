//! Check the embedded cabinets of a package without keeping whole files.
use super::{checksum, compound, file_hashes, inflate, long, strings, word};
use alloc::{collections::BTreeMap, vec, vec::Vec};
use anyos_std::crypto::Md5;

pub fn verify(
    size: usize,
    read: impl FnMut(usize, &mut [u8]) -> Option<()>,
) -> Option<(usize, usize, usize)> {
    let payload = stage(size, read, usize::MAX, |_| Some(()))?;
    Some((payload.files.len(), payload.bytes, payload.hashes))
}

pub struct Payload {
    // Cost the exact metadata snapshot used for CAB membership and hashes.
    // The source file can change or disappear after staging completes.
    metadata: compound::Streams,
    // File table primary keys, never destination paths.
    pub files: BTreeMap<alloc::string::String, core::ops::Range<usize>>,
    pub bytes: usize,
    pub hashes: usize,
}

// Decode one stored or MSZIP block. The history receives its output and
// serves as the dictionary of the next block in the same folder.
pub(super) fn block(
    method: usize,
    data: &[u8],
    length: usize,
    history: &mut Vec<u8>,
    input: &mut Vec<u8>,
) -> Option<()> {
    match method {
        0 if data.len() == length => {
            history.clear();
            history.extend_from_slice(data);
        }
        1 => {
            input.clear();
            let len = history.len() as u16;
            input.push(0);
            input.extend_from_slice(&len.to_le_bytes());
            input.extend_from_slice(&(!len).to_le_bytes());
            input.extend_from_slice(history);
            input.extend_from_slice(data.strip_prefix(b"CK")?);
            let count = history.len() + length;
            let decoded = inflate::inflate_with_output_capacity(input, count, count)?;
            if decoded.len() != count {
                return None;
            }
            history.clear();
            history.extend_from_slice(&decoded[count - length..]);
        }
        _ => return None,
    }
    Some(())
}

/// Append untrusted chunks to a private, initially empty scratch stream.
#[cfg(wxe_native_lzx)]
extern "C" {
    fn wxe_msi_lzx_step(
        state: *mut u32,
        bits: u32,
        data: *const u8,
        packed: u32,
        out: *mut u8,
        at: u32,
        pos: u32,
        size: u32,
        plain: *mut u8,
    ) -> i32;
}

/// The frames of one folder after another, in constant memory.
#[derive(Default)]
struct Frames {
    method: usize,
    /// Output of the last frame. It is the dictionary of the next MSZIP one.
    plain: Vec<u8>,
    input: Vec<u8>,
    #[cfg(wxe_native_lzx)]
    state: Vec<u32>,
    /// LZX output before the translation of calls, twice the window long.
    #[cfg(wxe_native_lzx)]
    window: Vec<u8>,
    #[cfg(wxe_native_lzx)]
    at: usize,
    #[cfg(wxe_native_lzx)]
    pos: usize,
}

impl Frames {
    fn start(&mut self, method: usize) -> Option<()> {
        self.method = method;
        self.plain.clear();
        match method {
            0 | 1 => Some(()),
            #[cfg(wxe_native_lzx)]
            m if m & 255 == 3 && (15..=21).contains(&(m >> 8)) => {
                self.state.resize(1024, 0);
                self.window.resize(2 << (m >> 8), 0);
                (self.at, self.pos) = (0, 0);
                Some(())
            }
            _ => None,
        }
    }

    fn next(&mut self, data: &[u8], length: usize) -> Option<()> {
        #[cfg(wxe_native_lzx)]
        if self.method & 255 == 3 {
            let window = self.window.len() / 2;
            if self.at + length > self.window.len() {
                self.window.copy_within(self.at - window..self.at, 0);
                self.at = window;
            }
            self.plain.resize(length, 0);
            // SAFETY: lzx.c checks the size and alignment of the state. The
            // frame fits behind "at", and "plain" has its full length.
            let ok = unsafe {
                wxe_msi_lzx_step(
                    self.state.as_mut_ptr(),
                    (self.method >> 8) as u32,
                    data.as_ptr(),
                    data.len() as u32,
                    self.window.as_mut_ptr(),
                    self.at as u32,
                    u32::try_from(self.pos).ok()?,
                    length as u32,
                    self.plain.as_mut_ptr(),
                )
            };
            self.at += length;
            self.pos += length;
            return (ok != 0).then_some(());
        }
        block(self.method, data, length, &mut self.plain, &mut self.input)
    }

    fn output(&self) -> &[u8] {
        &self.plain
    }
}

/// Only a fully validated cabinet yields a file index. Discard the scratch
/// stream on failure, including a failed flush or close by the caller.
pub fn stage(
    size: usize,
    mut read: impl FnMut(usize, &mut [u8]) -> Option<()>,
    budget: usize,
    mut append: impl FnMut(&[u8]) -> Option<()>,
) -> Option<Payload> {
    let db = compound::decode_metadata(size, &mut read)?;
    let pool = strings(&db)?;
    let media = super::media::table(&db, &pool)?;
    let rows = super::media::sequences(&db, &pool)?.len();
    let t = db.get("!File").filter(|t| rows != 0 && !t.is_empty())?;
    let mut hashes = file_hashes(&db, &pool, rows)?;
    let checked = hashes.len();
    let mut sizes = BTreeMap::new();
    for i in 0..rows {
        let key = *pool.get(word(t, i * 2)?)?;
        let n = long(t, 6 * rows + 4 * i)? ^ 0x80000000;
        if key.is_empty() || n > i32::MAX as usize || sizes.insert(key, n).is_some() {
            return None;
        }
    }
    let total = sizes.values().try_fold(0usize, |sum, &n| sum.checked_add(n))?;
    if total > budget {
        return None;
    }
    let mut index = BTreeMap::new();
    let mut last = 0;
    for medium in media {
        if medium.cabinet.is_empty() && medium.last == last {
            continue; // A medium without files needs no cabinet.
        }
        last = medium.last;
        let cab = compound::open_stream(size, &mut read, medium.cabinet.strip_prefix('#')?)?;
        unpack(&cab, &mut read, &mut sizes, &mut hashes, &mut index, &mut append)?;
    }
    (sizes.is_empty() && hashes.is_empty() && index.len() == rows).then_some(Payload {
        metadata: db,
        // Shared content counts once.
        bytes: index.values().map(|r| r.end).max().unwrap_or(0),
        files: index,
        hashes: checked,
    })
}

type Index = BTreeMap<alloc::string::String, core::ops::Range<usize>>;

/// Append the files of one cabinet. Every file has to be one that is still
/// expected, with the size and hash from the package.
fn unpack(
    cab: &compound::Stream,
    mut read: &mut dyn FnMut(usize, &mut [u8]) -> Option<()>,
    sizes: &mut BTreeMap<&str, usize>,
    hashes: &mut BTreeMap<&str, [u8; 16]>,
    index: &mut Index,
    append: &mut dyn FnMut(&[u8]) -> Option<()>,
) -> Option<()> {
    let mut head = [0; 36];
    cab.read_at(&mut read, 0, &mut head)?;
    let folders = word(&head, 26)?;
    let rows = word(&head, 28)?;
    if &head[..4] != b"MSCF"
        || long(&head, 8)? != cab.len
        || !(1..=super::MAX_ROWS).contains(&folders)
        || !(folders..=super::MAX_ROWS).contains(&rows)
    {
        return None;
    }
    // Space that the packer may keep for itself behind the header, in each
    // folder and in each block. Cabinets that continue others stay refused.
    let (reserve, folder_space, block_space) = match word(&head, 30)? {
        0 => (0, 0, 0),
        4 => {
            let mut sizes = [0; 4];
            cab.read_at(&mut read, 36, &mut sizes)?;
            (4 + word(&sizes, 0)?, sizes[2] as usize, sizes[3] as usize)
        }
        _ => return None,
    };
    let entry = 8 + folder_space;
    if long(&head, 16)? != 36 + reserve + entry * folders {
        return None;
    }
    let mut directory = vec![0; entry * folders];
    cab.read_at(&mut read, 36 + reserve, &mut directory)?;
    let mut pos = long(&directory, 0)?;
    let start = 36 + reserve + directory.len();
    let table_size = pos.checked_sub(start)?;
    if table_size > rows * (16 + 256) {
        return None;
    }
    let mut files = vec![0; table_size];
    cab.read_at(&mut read, start, &mut files)?;
    let mut rest = files.as_slice();
    let mut entries = Vec::with_capacity(rows);
    for _ in 0..rows {
        let n = long(rest, 0)?;
        let offset = long(rest, 4)?;
        let folder = word(rest, 8)?;
        rest = rest.get(16..)?;
        let end = rest.iter().position(|&b| b == 0)?;
        let key = core::str::from_utf8(&rest[..end]).ok()?;
        if folder >= folders || sizes.remove(key)? != n {
            return None;
        }
        entries.push((folder, offset, n, hashes.remove(key), key));
        rest = &rest[end + 1..];
    }
    if !rest.is_empty() {
        return None;
    }
    let mut cursor = index.values().map(|r| r.end).max().unwrap_or(0);
    let done = index.len();
    entries.sort_unstable();
    let mut entries = entries.into_iter().peekable();
    let packet_head = 8 + block_space;
    let mut packet = vec![0; 65535 + packet_head];
    let mut frames = Frames::default();
    for folder in 0..folders {
        let base = folder * entry;
        if long(&directory, base)? != pos {
            return None;
        }
        let blocks = word(&directory, base + 4)?;
        let method = word(&directory, base + 6)?;
        frames.start(method)?;
        let mut offset = 0;
        let mut frame = 0;
        let mut available = 0;
        let mut previous: Option<(usize, usize, [u8; 16])> = None;
        while entries.peek().is_some_and(|e| e.0 == folder) {
            let (_, start, n, expected, key) = entries.next()?;
            // Identical files can share their place in the folder.
            if let Some(digest) = previous.filter(|p| (p.0, p.1) == (start, n) && n != 0).map(|p| p.2) {
                if expected.is_some_and(|hash| !super::matches_file_hash(n, digest, hash)) {
                    return None;
                }
                index.insert(key.into(), cursor - n..cursor);
                continue;
            }
            if offset != start {
                return None;
            }
            let mut md5 = Md5::new();
            let mut left = n;
            while left != 0 {
                if available == 0 {
                    if frame == blocks {
                        return None;
                    }
                    cab.read_at(&mut read, pos, &mut packet[..packet_head])?;
                    let bytes = word(&packet, 4)?;
                    let length = word(&packet, 6)?;
                    if !(1..=32768).contains(&length) || (frame + 1 < blocks && length != 32768) {
                        return None;
                    }
                    cab.read_at(&mut read, pos + packet_head, &mut packet[packet_head..packet_head + bytes])?;
                    let sum = long(&packet, 0)? as u32;
                    if sum != 0 && checksum(&packet[4..packet_head + bytes]) != sum {
                        return None;
                    }
                    frames.next(&packet[packet_head..packet_head + bytes], length)?;
                    pos += packet_head + bytes;
                    frame += 1;
                    available = length;
                }
                let take = available.min(left);
                let output = frames.output();
                let at = output.len() - available;
                md5.update(&output[at..at + take]);
                append(&output[at..at + take])?;
                left -= take;
                available -= take;
            }
            let digest = md5.finish();
            if expected.is_some_and(|hash| !super::matches_file_hash(n, digest, hash)) {
                return None;
            }
            index.insert(key.into(), cursor..cursor + n);
            previous = Some((start, n, digest));
            cursor += n;
            offset += n;
        }
        if available != 0 || frame != blocks {
            return None;
        }
    }
    (pos == cab.len && entries.next().is_none() && index.len() == done + rows).then_some(())
}

/// Resolve default File destinations for a private staging tree. This
/// preview cannot authorize installation or replace the action planner.
pub fn destinations(
    payload: &Payload,
) -> Option<BTreeMap<alloc::string::String, core::ops::Range<usize>>> {
    let db = &payload.metadata;
    let pool = strings(db)?;
    let preview = super::sequence::preview(db)?;
    let selected = preview
        .features
        .into_iter()
        .map(|(id, active)| Some((id, active?)))
        .collect::<Option<BTreeMap<_, _>>>()?;
    let (_, paths, _) = super::targets(
        db,
        &pool,
        &selected,
        &preview.components,
        &preview.aliases,
        &preview.overrides,
        true,
    )?;
    let table = db.get("!File")?;
    let rows = payload.files.len();
    if rows == 0 || ![18 * rows, 20 * rows].contains(&table.len()) {
        return None;
    }
    let mut keys = alloc::collections::BTreeSet::new();
    let mut names = alloc::collections::BTreeSet::new();
    let mut result = BTreeMap::new();
    for row in 0..rows {
        let field = |col: usize| pool.get(word(table, 2 * (col * rows + row))?).copied();
        let id = field(0)?;
        let range = payload.files.get(id)?;
        let len = long(table, 6 * rows + 4 * row)? ^ 0x80000000;
        if !keys.insert(id) || range.len() != len || range.end > payload.bytes {
            return None;
        }
        let (dir, _, active, _) = paths.get(field(1)?)?;
        if !active {
            continue;
        }
        let file = super::target_name(field(2)?, false)?;
        let path = if dir.is_empty() {
            file.into()
        } else {
            alloc::format!("{dir}/{file}")
        };
        if path.len() > 220 || !names.insert(path.to_ascii_lowercase()) {
            return None;
        }
        result.insert(path, range.clone());
    }
    Some(result)
}

/// Only plan a fresh staging result. Do not query or dispatch actions
/// before the full cabinet and private scratch have been verified. The
/// callback runs on the same metadata snapshot as both planning stages.
#[cfg(not(feature = "host"))]
pub(super) fn plan_staged<'a>(
    size: usize,
    read: impl FnMut(usize, &mut [u8]) -> Option<()>,
    budget: usize,
    append: impl FnMut(&[u8]) -> Option<()>,
    finish: impl FnOnce(usize) -> Option<&'a dyn Fn(usize, &mut [u8]) -> bool>,
    prepare: impl FnOnce(&compound::Streams) -> Result<super::options::Options, u32>,
) -> Result<super::Package<super::transaction::Input<'a>>, u32> {
    let payload = stage(size, read, budget, append).ok_or(1620u32)?;
    let read_at = finish(payload.bytes).ok_or(1603u32)?;
    let db = &payload.metadata;
    let options = prepare(db)?;
    super::plan_with(db, &options, |_| {
        Some(
            payload
                .files
                .into_iter()
                .map(|(key, range)| {
                    (
                        key,
                        super::transaction::Input::Staged {
                            at: range.start,
                            len: range.len(),
                            read_at,
                        },
                    )
                })
                .collect(),
        )
    })
    .ok_or(1620u32)
}

#[cfg(all(test, not(feature = "host")))]
pub(crate) fn plan_default<'a>(
    size: usize,
    read: impl FnMut(usize, &mut [u8]) -> Option<()>,
    budget: usize,
    append: impl FnMut(&[u8]) -> Option<()>,
    finish: impl FnOnce(usize) -> Option<&'a dyn Fn(usize, &mut [u8]) -> bool>,
) -> Option<super::Package<super::transaction::Input<'a>>> {
    plan_staged(size, read, budget, append, finish, |db| {
        if db.get("!Binary").is_some_and(|t| !t.is_empty()) {
            return Err(1620);
        }
        Ok(Default::default())
    })
    .ok()
}

#[cfg(all(test, wxe_native_lzx))]
mod tests {
    use super::*;

    #[test]
    fn lzx_folder_longer_than_its_window() {
        const FRAME: usize = 32768;
        let plain: Vec<u8> = (0..5 * FRAME - 100).map(|i| (i * 7 + i / 251) as u8 & 0x7f).collect();
        // One stored block: no translation of calls, type 3, 24-bit length.
        let bits = 3u32 << 28 | (plain.len() as u32) << 4;
        let mut head = Vec::new();
        head.extend(((bits >> 16) as u16).to_le_bytes());
        head.extend((bits as u16).to_le_bytes());
        head.extend([1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0]); // last distances
        let mut frames = Frames::default();
        frames.start(15 << 8 | 3).unwrap();
        for (i, part) in plain.chunks(FRAME).enumerate() {
            let packed = if i == 0 { [&head[..], part].concat() } else { part.to_vec() };
            frames.next(&packed, part.len()).unwrap();
            assert!(frames.output() == part, "frame {i}");
        }
        frames.start(15 << 8 | 3).unwrap();
        assert!(frames.next(&plain[..FRAME], FRAME).is_none());
        assert!(frames.start(22 << 8 | 3).is_none());
    }
}
