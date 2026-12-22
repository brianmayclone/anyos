//! Check a single embedded stored/MSZIP cabinet without keeping whole files.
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

/// Append untrusted chunks to a private, initially empty scratch stream.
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
    let media = db.get("!Media")?;
    if !matches!(media.len(), 12 | 14) || word(media, 0)? != 0x8001 {
        return None;
    }
    let id = pool.get(word(media, media.len() - 6)?)?.strip_prefix('#')?;
    let cab = compound::open_stream(size, &mut read, id)?;
    let mut head = [0; 36];
    cab.read_at(&mut read, 0, &mut head)?;
    let folders = word(&head, 26)?;
    let rows = word(&head, 28)?;
    if &head[..4] != b"MSCF"
        || long(&head, 8)? != cab.len
        || !(1..=512).contains(&folders)
        || !(folders..=512).contains(&rows)
        || word(&head, 30)? != 0
        || long(&head, 16)? != 36 + 8 * folders
    {
        return None;
    }
    let t = db.get("!File")?;
    if ![18 * rows, 20 * rows].contains(&t.len()) {
        return None;
    }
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
    let mut directory = vec![0; 8 * folders];
    cab.read_at(&mut read, 36, &mut directory)?;
    let mut pos = long(&directory, 0)?;
    let start = 36 + directory.len();
    let table_size = pos.checked_sub(start)?;
    if table_size > rows * (16 + 256) {
        return None;
    }
    let mut files = vec![0; table_size];
    cab.read_at(&mut read, start, &mut files)?;
    let mut rest = files.as_slice();
    let mut entries = Vec::with_capacity(rows);
    let mut total = 0usize;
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
        total = total.checked_add(n)?;
        entries.push((folder, offset, n, hashes.remove(key), key));
        rest = &rest[end + 1..];
    }
    if total > budget || !rest.is_empty() || !sizes.is_empty() || !hashes.is_empty() {
        return None;
    }
    let mut index = BTreeMap::new();
    let mut cursor = 0usize;
    entries.sort_unstable();
    let mut entries = entries.into_iter().peekable();
    let mut packet = vec![0; 65535 + 8];
    let mut input = Vec::with_capacity(65535 + 32768 + 5);
    let mut history = Vec::with_capacity(32768);
    for folder in 0..folders {
        let base = folder * 8;
        if long(&directory, base)? != pos {
            return None;
        }
        let blocks = word(&directory, base + 4)?;
        let method = word(&directory, base + 6)?;
        if !matches!(method, 0 | 1) {
            return None;
        }
        let mut offset = 0;
        let mut frame = 0;
        history.clear();
        let mut available = 0;
        while entries.peek().is_some_and(|e| e.0 == folder) {
            let (_, start, n, expected, key) = entries.next()?;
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
                    cab.read_at(&mut read, pos, &mut packet[..8])?;
                    let bytes = word(&packet, 4)?;
                    let length = word(&packet, 6)?;
                    if !(1..=32768).contains(&length) || (frame + 1 < blocks && length != 32768) {
                        return None;
                    }
                    cab.read_at(&mut read, pos + 8, &mut packet[8..8 + bytes])?;
                    let sum = long(&packet, 0)? as u32;
                    if sum != 0 && checksum(&packet[4..8 + bytes]) != sum {
                        return None;
                    }
                    let data = &packet[8..8 + bytes];
                    match method {
                        0 if bytes == length => {
                            history.clear();
                            history.extend_from_slice(data);
                        }
                        1 => {
                            input.clear();
                            let len = history.len() as u16;
                            input.push(0);
                            input.extend_from_slice(&len.to_le_bytes());
                            input.extend_from_slice(&(!len).to_le_bytes());
                            input.extend_from_slice(&history);
                            input.extend_from_slice(data.strip_prefix(b"CK")?);
                            let count = history.len() + length;
                            let decoded =
                                inflate::inflate_with_output_capacity(&input, count, count)?;
                            if decoded.len() != count {
                                return None;
                            }
                            history.clear();
                            history.extend_from_slice(&decoded[count - length..]);
                        }
                        _ => return None,
                    }
                    pos += 8 + bytes;
                    frame += 1;
                    available = length;
                }
                let take = available.min(left);
                let at = history.len() - available;
                if expected.is_some() {
                    md5.update(&history[at..at + take]);
                }
                append(&history[at..at + take])?;
                left -= take;
                available -= take;
            }
            if expected.is_some_and(|hash| !super::matches_file_hash(n, md5.finish(), hash)) {
                return None;
            }
            index.insert(key.into(), cursor..cursor + n);
            cursor += n;
            offset += n;
        }
        if available != 0 || frame != blocks {
            return None;
        }
    }
    (pos == cab.len && entries.next().is_none() && cursor == total && index.len() == rows)
        .then_some(Payload {
            metadata: db,
            files: index,
            bytes: total,
            hashes: checked,
        })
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

/// Only plan a fresh staging result, never a caller-provided destination
/// preview or mutable index. Finish closes the writer and returns a reader
/// for the same private snapshot. Binary payload streams are not retained
/// by the metadata decoder, so they cannot authorize custom actions.
#[cfg(not(feature = "host"))]
pub(super) fn plan_staged<'a>(
    size: usize,
    read: impl FnMut(usize, &mut [u8]) -> Option<()>,
    budget: usize,
    append: impl FnMut(&[u8]) -> Option<()>,
    finish: impl FnOnce(usize) -> Option<&'a dyn Fn(usize, &mut [u8]) -> bool>,
    options: &super::options::Options,
    expected: Option<&compound::Streams>,
) -> Option<super::Package<super::transaction::Input<'a>>> {
    let payload = stage(size, read, budget, append)?;
    let read_at = finish(payload.bytes)?;
    let db = &payload.metadata;
    if expected.is_some_and(|snapshot| snapshot != db)
        || db.get("!Binary").is_some_and(|t| !t.is_empty())
    {
        return None;
    }
    // stage() validated the only Media row against this exact metadata.
    super::plan_with(db, options, |_| {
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
}

#[cfg(all(test, not(feature = "host")))]
pub(crate) fn plan_default<'a>(
    size: usize,
    read: impl FnMut(usize, &mut [u8]) -> Option<()>,
    budget: usize,
    append: impl FnMut(&[u8]) -> Option<()>,
    finish: impl FnOnce(usize) -> Option<&'a dyn Fn(usize, &mut [u8]) -> bool>,
) -> Option<super::Package<super::transaction::Input<'a>>> {
    plan_staged(
        size,
        read,
        budget,
        append,
        finish,
        &Default::default(),
        None,
    )
}
