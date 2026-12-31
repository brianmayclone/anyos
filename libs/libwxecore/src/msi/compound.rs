//! The outer storage of a CFB v3/v4 MSI file. Storages inside it, such as the
//! transforms of an installer for many languages, are left alone. Follow FAT chains within a fixed package budget.
use alloc::{collections::BTreeMap, string::String, vec::Vec};
pub(super) fn word(b: &[u8], i: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?) as usize)
}
pub(super) fn long(b: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize)
}
const END: usize = 0xffff_fffe;
const FREE: usize = 0xffff_ffff;
const FAT_SECTOR: usize = 0xffff_fffd;
const DIFAT_SECTOR: usize = 0xffff_fffc;
const DIRECTORY_LIMIT: usize = 128 * 16384;
const FAT_LIMIT: usize = 8 * 1024 * 1024;
type ReadAt<'a> = dyn FnMut(usize, &mut [u8]) -> Option<()> + 'a;

fn reserve(bytes: usize) -> Option<Vec<u8>> {
    let mut buffer = Vec::new();
    buffer.try_reserve_exact(bytes).ok()?;
    Some(buffer)
}

// Extension sectors hold additional FAT IDs followed by a link DWORD.
fn read_fat(
    header: &[u8],
    sector: usize,
    sectors: usize,
    read: &mut ReadAt<'_>,
) -> Option<Vec<u8>> {
    let count = long(header, 44)?;
    let pages = long(header, 72)?;
    let per_page = sector / 4 - 1;
    let size = count.checked_mul(sector)?;
    if count < sectors.div_ceil(sector / 4)
        || size > FAT_LIMIT
        || pages != count.saturating_sub(109).div_ceil(per_page)
        || count.checked_add(pages)? > sectors
    {
        return None;
    }
    let mut seen = reserve(sectors.div_ceil(8))?;
    seen.resize(sectors.div_ceil(8), 0);
    let mut claim = |id: usize| {
        if id >= sectors {
            return None;
        }
        let mask = 1 << (id % 8);
        let slot = &mut seen[id / 8];
        if *slot & mask != 0 {
            return None;
        }
        *slot |= mask;
        Some((id + 1) * sector)
    };
    let mut fat = reserve(size)?;
    let mut markers = Vec::new();
    markers.try_reserve_exact(count + pages).ok()?;
    let mut page = reserve(sector)?;
    page.resize(sector, 0);
    let mut next = long(header, 68)?;
    for index in 0..=pages {
        let ids = if index == 0 {
            &header[76..512]
        } else {
            read(claim(next)?, &mut page)?;
            markers.push((next, DIFAT_SECTOR));
            next = long(&page, sector - 4)?;
            &page[..sector - 4]
        };
        for slot in ids.chunks_exact(4) {
            if fat.len() == size {
                break;
            }
            let id = long(slot, 0)?;
            let pos = fat.len();
            fat.resize(pos + sector, 0);
            read(claim(id)?, &mut fat[pos..])?;
            markers.push((id, FAT_SECTOR));
        }
    }
    // Older MSI writers also use FREE for the last extension link.
    if pages > 0 && !matches!(next, END | FREE) {
        return None;
    }
    for (id, expected) in markers {
        if long(&fat, id * 4)? != expected {
            return None;
        }
    }
    Some(fat)
}

fn chain(
    fat: &mut [u8],
    sectors: usize,
    size: usize,
    id: usize,
    len: Option<usize>,
    mut read: Option<&mut ReadAt<'_>>,
) -> Option<Vec<u8>> {
    let cap = len.unwrap_or(DIRECTORY_LIMIT);
    let mut out = reserve(if read.is_some() { cap } else { 0 })?;
    walk_chain(fat, sectors, size, id, len, |sector, start, end| {
        if let Some(fetch) = read.as_mut() {
            out.resize(end, 0);
            fetch(sector * size, &mut out[start..end])?;
        }
        Some(())
    })?;
    Some(out)
}

// Destructively consume each FAT entry exactly once. This bounds cyclic or
// aliased chains even for skipped streams. Never touch a skipped payload.
fn walk_chain(
    fat: &mut [u8],
    sectors: usize,
    size: usize,
    mut id: usize,
    len: Option<usize>,
    mut visit: impl FnMut(usize, usize, usize) -> Option<()>,
) -> Option<()> {
    let cap = len.unwrap_or(DIRECTORY_LIMIT);
    let mut used = 0;
    while id != END {
        if id >= sectors || used >= cap {
            return None;
        }
        let next = long(fat, id * 4)?;
        if next != END && next >= sectors {
            return None;
        }
        fat[id * 4..id * 4 + 4].fill(0xff);
        let end = (used + size).min(cap);
        visit(id, used, end)?;
        used = end;
        id = next;
    }
    if len.is_some() && used != cap {
        return None;
    }
    Some(())
}
fn stream_name(entry: &[u8]) -> Option<String> {
    let len = word(entry, 64)?;
    if !(2..=64).contains(&len) || len % 2 != 0 || word(entry, len - 2)? != 0 {
        return None;
    }
    let mut s = String::new();
    let digits = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz._";
    for pair in entry[..len - 2].chunks_exact(2) {
        let n = word(pair, 0)?;
        match n {
            0x3800..=0x47ff => {
                s.push(digits[n & 63] as char);
                s.push(digits[(n - 0x3800) >> 6] as char)
            }
            0x4800..=0x483f => s.push(digits[n & 63] as char),
            0x4840 if s.is_empty() => s.push('!'),
            33 => return None,
            _ => s.push(char::from_u32(n as u32)?),
        }
    }
    Some(s)
}

/// Which entries lie directly in the outer storage. None if the package has no
/// storages inside, so that all of them do.
fn outer_entries(dir: &[u8]) -> Option<Option<Vec<bool>>> {
    const NONE: usize = 0xffff_ffff;
    let count = dir.len() / 128;
    if !dir.chunks_exact(128).skip(1).any(|e| e[66] == 1) {
        return Some(None);
    }
    let mut outer = Vec::new();
    outer.try_reserve_exact(count).ok()?;
    outer.resize(count, false);
    // The entries of a storage form a binary tree.
    let mut open = alloc::vec![long(dir, 76)?];
    while let Some(id) = open.pop() {
        if id == NONE {
            continue;
        }
        if id == 0 || id >= count || core::mem::replace(&mut outer[id], true) || !matches!(dir[id * 128 + 66], 1 | 2) {
            return None;
        }
        open.push(long(dir, id * 128 + 68)?);
        open.push(long(dir, id * 128 + 72)?);
    }
    Some(Some(outer))
}
pub(super) type Streams = BTreeMap<String, Vec<u8>>;
pub(super) const MAX_INPUT: usize = 16 * 1024 * 1024;
pub(super) fn decode(b: &[u8]) -> Option<Streams> {
    if b.len() > MAX_INPUT {
        return None;
    }
    decode_storage(b.len(), false, None, &mut |at, out| {
        out.copy_from_slice(b.get(at..at.checked_add(out.len())?)?);
        Some(())
    })
}

/// Table-only scan for inventory and preflight. The callback must fill the
/// whole slice from the requested absolute file offset. Never use this map
/// as an installation payload.
pub(super) fn decode_metadata(
    size: usize,
    mut read_at: impl FnMut(usize, &mut [u8]) -> Option<()>,
) -> Option<Streams> {
    decode_storage(size, true, None, &mut read_at)
}

// Sector indices, not byte offsets. Even a completely fragmented chain
// requires at most two words per FAT entry, independent of cabinet bytes.
struct Extent {
    logical: u32,
    physical: u32,
}

pub(super) struct Stream {
    pub(super) len: usize,
    sector: usize,
    extents: Vec<Extent>,
    mini: Vec<u8>,
}

impl Stream {
    fn record(&mut self, sector: usize, logical: usize) -> Option<()> {
        if let Some(prev) = self.extents.last() {
            if prev.physical as usize + (logical - prev.logical as usize) == sector {
                return Some(());
            }
        }
        self.extents.try_reserve(1).ok()?;
        self.extents.push(Extent {
            logical: u32::try_from(logical).ok()?,
            physical: u32::try_from(sector).ok()?,
        });
        Some(())
    }

    /// The caller must keep the original file open and discard the result
    /// on any read failure. Only intersecting physical extents are read.
    pub(super) fn read_at(
        &self,
        read_at: &mut ReadAt<'_>,
        mut offset: usize,
        mut buf: &mut [u8],
    ) -> Option<()> {
        if offset.checked_add(buf.len())? > self.len {
            return None;
        }
        if buf.is_empty() {
            return Some(());
        }
        if !self.mini.is_empty() {
            buf.copy_from_slice(self.mini.get(offset..offset + buf.len())?);
            return Some(());
        }
        let mut i = self
            .extents
            .partition_point(|r| r.logical as usize <= offset / self.sector)
            .checked_sub(1)?;
        while !buf.is_empty() {
            let run = self.extents.get(i)?;
            let within = offset - run.logical as usize * self.sector;
            // Physical sector zero follows the CFB header sector.
            let at = (run.physical as usize + 1) * self.sector + within;
            i += 1;
            let end = self
                .extents
                .get(i)
                .map_or(self.len, |r| r.logical as usize * self.sector);
            let take = (end - offset).min(buf.len());
            let (dst, rest) = buf.split_at_mut(take);
            read_at(at, dst)?;
            offset += take;
            buf = rest;
        }
        Some(())
    }
}

/// Validate the entire storage before exposing a stream. The ordinary
/// MiniFAT reader can retain one small stream (strictly under 4096 bytes).
pub(super) fn open_stream(size: usize, read_at: &mut ReadAt<'_>, name: &str) -> Option<Stream> {
    let mut stream = Stream {
        len: 0,
        sector: 0,
        extents: Vec::new(),
        mini: Vec::new(),
    };
    decode_storage(size, false, Some((name, &mut stream)), read_at)?;
    (stream.len != 0).then_some(stream)
}

fn opaque_resource(name: &str) -> bool {
    name.starts_with("Icon.") || name.starts_with("ISSetupFile.")
}

fn metadata_name(name: &str) -> bool {
    name.starts_with('!') || name == "\u{5}SummaryInformation"
}

fn decode_storage(
    size: usize,
    metadata: bool,
    mut mapping: Option<(&str, &mut Stream)>,
    read_at: &mut ReadAt<'_>,
) -> Option<Streams> {
    if size < 512 {
        return None;
    }
    let mut header = [0; 512];
    read_at(0, &mut header)?;
    let b = &header[..];
    let sector = match b.get(26..34)? {
        [3, 0, 254, 255, 9, 0, 6, 0] => 512,
        [4, 0, 254, 255, 12, 0, 6, 0] => 4096,
        _ => return None,
    };
    if size < sector
        || size % sector != 0
        || b.get(..8)? != [208, 207, 17, 224, 161, 177, 26, 225]
        || long(b, 56)? != 4096
    {
        return None;
    }
    // Sectors that the FAT does not describe belong to no stream. Some packages
    // have such a tail.
    let described = long(b, 44)?.checked_mul(sector / 4)?;
    let sectors = (size / sector - 1).min(described);
    let mut fat = read_fat(b, sector, sectors, read_at)?;
    let mut read = |offset: usize, out: &mut [u8]| read_at(offset.checked_add(sector)?, out);
    let dir = chain(
        &mut fat,
        sectors,
        sector,
        long(b, 48)?,
        None,
        Some(&mut read),
    )?;
    if sector == 4096 {
        let header = long(b, 40)?;
        let chain = dir.len() / sector;
        if header != chain {
            #[cfg(feature = "msi-snapshot-trace")]
            {
                let line = alloc::format!("[wxe-msi] CFB v4 directory sectors: header={header} chain={chain}\n");
                anyos_std::fs::write(2, line.as_bytes());
            }
            return None;
        }
    }
    if long(&dir, 124)? != 0
        || *dir.get(66)? != 5
        || dir.get(80..96)?
            != [
                0x84, 0x10, 0x0c, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46,
            ]
    {
        return None;
    }
    let mini_size = long(&dir, 120)?;
    let index_size = long(b, 64)?.checked_mul(sector)?;
    if mini_size > MAX_INPUT || index_size > MAX_INPUT / 16 {
        return None;
    }
    // Do not fetch the MiniFAT backing stream again for a regular CAB.
    let need_mini = mapping.as_ref().is_none_or(|(wanted, _)| {
        dir.chunks_exact(128).skip(1).any(|e| {
            e[66] == 2 && long(e, 120).is_some_and(|len| len < 4096)
                && stream_name(e).as_deref() == Some(*wanted)
        })
    });
    let mini = chain(
        &mut fat,
        sectors,
        sector,
        long(&dir, 116)?,
        Some(mini_size),
        if need_mini {
            Some(&mut read)
        } else {
            None
        },
    )?;
    let mut index = chain(
        &mut fat,
        sectors,
        sector,
        long(b, 60)?,
        Some(index_size),
        Some(&mut read),
    )?;
    let mut read_mini = |at: usize, out: &mut [u8]| {
        out.copy_from_slice(mini.get(at..at.checked_add(out.len())?)?);
        Some(())
    };
    let mut streams = Streams::new();
    let mut budget = size.min(MAX_INPUT);
    let mut logical = size;
    let outer = outer_entries(&dir)?;
    for (id, e) in dir.chunks_exact(128).enumerate().skip(1) {
        if e[66] == 0 || outer.as_ref().is_some_and(|o| !o[id] || e[66] == 1) {
            continue;
        }
        if e[66] != 2 || long(e, 124)? != 0 {
            return None;
        }
        let len = long(e, 120)?;
        logical = logical.checked_sub(len)?;
        let name = stream_name(e)?;
        let first = long(e, 116)?;
        let keep = mapping.is_none() && (!metadata || metadata_name(&name));
        if keep {
            budget = budget.checked_sub(len)?;
        }
        let data = if let Some((_, stream)) = mapping.as_mut().filter(|(wanted, _)| name == *wanted)
        {
            stream.len = len;
            stream.sector = sector;
            if len < 4096 {
                stream.mini = chain(
                    &mut index,
                    mini_size / 64,
                    64,
                    first,
                    Some(len),
                    Some(&mut read_mini),
                )?;
            } else {
                walk_chain(
                    &mut fat,
                    sectors,
                    sector,
                    first,
                    Some(len),
                    |id, start, _| stream.record(id, start / sector),
                )?;
            }
            Vec::new()
        } else if len == 0 {
            Vec::new()
        } else if len < 4096 {
            chain(
                &mut index,
                mini_size / 64,
                64,
                first,
                Some(len),
                if keep { Some(&mut read_mini) } else { None },
            )?
        } else {
            chain(
                &mut fat,
                sectors,
                sector,
                first,
                Some(len),
                if keep { Some(&mut read) } else { None },
            )?
        };
        // Preserve only existence for opaque installer resources. Payloads
        // are opened separately by name, never from this metadata marker.
        let data = if metadata && len > 0 && opaque_resource(&name) {
            alloc::vec![1]
        } else {
            data
        };
        if streams.insert(name, data).is_some() {
            return None;
        }
    }
    if mapping.is_some() {
        return Some(streams);
    }
    if metadata {
        streams.retain(|name, _| metadata_name(name) || opaque_resource(name));
    }
    normalize_pool(&mut streams)?;
    trim_features(&mut streams);
    Some(streams)
}

// Authoring tools append columns of their own to the Feature table. Columns
// are stored one after another, so the eight documented ones come first.
fn trim_features(streams: &mut Streams) {
    let width = super::strings(streams)
        .and_then(|pool| super::table_width(streams, &pool, "Feature"));
    let (Some(width), Some(table)) = (width, streams.get_mut("!Feature")) else {
        return;
    };
    if width > 16 && table.len() % width == 0 {
        table.truncate(table.len() / width * 16);
    }
}

// MSI string lengths are byte counts in the database code page. Normalize
// both streams together so table references retain the same string IDs.
fn normalize_pool(streams: &mut Streams) -> Option<()> {
    let Some(pool) = streams.get("!_StringPool") else {
        return Some(());
    };
    if long(pool, 0)? != 1252 {
        return Some(());
    }
    let raw = streams.get("!_StringData")?;
    if raw.is_ascii() {
        return Some(());
    }
    if pool.len() % 4 != 0 || pool.len() > 65536 * 4 {
        return None;
    }
    let mut index = pool.clone();
    index[..4].copy_from_slice(&65001u32.to_le_bytes());
    let mut text = String::new();
    let mut rest = raw.as_slice();
    const C1: [u16; 32] = [
        0x20ac, 0x81, 0x201a, 0x192, 0x201e, 0x2026, 0x2020, 0x2021, 0x2c6, 0x2030, 0x160, 0x2039,
        0x152, 0x8d, 0x17d, 0x8f, 0x90, 0x2018, 0x2019, 0x201c, 0x201d, 0x2022, 0x2013, 0x2014,
        0x2dc, 0x2122, 0x161, 0x203a, 0x153, 0x9d, 0x17e, 0x178,
    ];
    for entry in index[4..].chunks_exact_mut(4) {
        let n = word(entry, 0)?;
        let start = text.len();
        for &byte in rest.get(..n)? {
            let code = match byte {
                0x80..=0x9f => C1[(byte - 0x80) as usize],
                _ => byte as u16,
            };
            let ch = char::from_u32(code as u32)?;
            if text.len() + ch.len_utf8() > MAX_INPUT {
                return None;
            }
            text.try_reserve(ch.len_utf8()).ok()?;
            text.push(ch);
        }
        let bytes = u16::try_from(text.len() - start).ok()?;
        entry[..2].copy_from_slice(&bytes.to_le_bytes());
        rest = &rest[n..];
    }
    if !rest.is_empty() {
        return None;
    }
    streams.insert("!_StringPool".into(), index);
    streams.insert("!_StringData".into(), text.into_bytes());
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ansi_strings_keep_their_ids_and_reference_counts() {
        let mut db = Streams::new();
        db.insert(
            "!_StringPool".into(),
            vec![228, 4, 0, 0, 2, 0, 5, 0, 1, 0, 1, 0],
        );
        db.insert("!_StringData".into(), vec![b'S', 0xed, 0x80]);
        normalize_pool(&mut db).unwrap();
        assert_eq!(db["!_StringData"], "Sí€".as_bytes());
        assert_eq!(db["!_StringPool"], [233, 253, 0, 0, 3, 0, 5, 0, 3, 0, 1, 0]);
        db.insert("!_StringPool".into(), vec![228, 4, 0, 0, 8, 0, 1, 0]);
        assert!(normalize_pool(&mut db).is_none());
    }

    #[test]
    fn version_four_sector_offsets() {
        let mut b = vec![0u8; 4096 * 3];
        b[..8].copy_from_slice(&[208, 207, 17, 224, 161, 177, 26, 225]);
        b[26..34].copy_from_slice(&[4, 0, 254, 255, 12, 0, 6, 0]);
        for (off, value) in [
            (40, 1u32),
            (44, 1),
            (48, 1),
            (56, 4096),
            (60, END as u32),
            (4096, 0xffff_fffd),
            (4100, END as u32),
            (8192 + 116, END as u32),
        ] {
            b[off..off + 4].copy_from_slice(&value.to_le_bytes());
        }
        b[8192 + 66] = 5;
        b[8192 + 80..8192 + 96].copy_from_slice(&[
            0x84, 0x10, 0x0c, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46,
        ]);
        assert!(decode(&b).unwrap().is_empty());
        b[40] = 2;
        assert!(decode(&b).is_none());

        // A second directory sector must be part of the FAT chain, not
        // merely present in the file. Check both directions of mismatch.
        b.resize(4096 * 4, 0);
        b[4100..4104].copy_from_slice(&2u32.to_le_bytes());
        b[4104..4108].copy_from_slice(&(END as u32).to_le_bytes());
        for declared in [1, 2, 3] {
            b[40] = declared;
            let db = decode_metadata(b.len(), |at, out| {
                out.copy_from_slice(b.get(at..at + out.len())?);
                Some(())
            });
            assert_eq!(db.is_some(), declared == 2);
        }
    }

    #[test]
    fn only_the_outer_storage_counts() {
        const NONE: usize = 0xffff_ffff;
        // Root, table, storage with a table of the same name, table.
        let mut dir = vec![0u8; 128 * 5];
        for (id, kind, left, right, child) in
            [(0, 5, NONE, NONE, 2), (1, 2, NONE, NONE, NONE), (2, 1, 1, 4, 3), (3, 2, NONE, NONE, NONE), (4, 2, NONE, NONE, NONE)]
        {
            dir[id * 128 + 66] = kind;
            for (at, value) in [(68, left), (72, right), (76, child)] {
                set(&mut dir, id * 128 + at, value);
            }
        }
        assert_eq!(outer_entries(&dir).unwrap().unwrap(), [false, true, true, false, true]);
        set(&mut dir, 4 * 128 + 68, 1); // two ways to one entry
        assert!(outer_entries(&dir).is_none());
        set(&mut dir, 4 * 128 + 68, 5);
        assert!(outer_entries(&dir).is_none());
        dir[2 * 128 + 66] = 2;
        assert_eq!(outer_entries(&dir), Some(None));
    }
    fn set(b: &mut [u8], at: usize, value: usize) {
        b[at..at + 4].copy_from_slice(&(value as u32).to_le_bytes());
    }

    // Only the header, FAT, DIFAT, directory and one table are materialized.
    // The following 16+ MiB data stream must never reach read_at.
    const FAT: usize = 370;
    const SECTORS: usize = FAT * 128;
    const DIF: usize = (FAT + 1) * 512;
    const DIR: usize = (FAT + 3 + 1) * 512;
    const DATA: usize = FAT + 3 + 1 + 8;
    fn sparse() -> Vec<u8> {
        let mut b = vec![0u8; (DATA + 1) * 512];
        b[..8].copy_from_slice(&[208, 207, 17, 224, 161, 177, 26, 225]);
        b[26..34].copy_from_slice(&[3, 0, 254, 255, 9, 0, 6, 0]);
        for (off, value) in [
            (44, FAT),
            (48, FAT + 3),
            (56, 4096),
            (60, END),
            (68, FAT),
            (72, 3),
        ] {
            set(&mut b, off, value);
        }
        for i in 0..FAT {
            let at = if i < 109 {
                76 + i * 4
            } else {
                DIF + (i - 109) / 127 * 512 + (i - 109) % 127 * 4
            };
            set(&mut b, at, i);
            set(&mut b, 512 + i * 4, FAT_SECTOR);
        }
        for i in 0..3 {
            set(
                &mut b,
                DIF + i * 512 + 508,
                if i == 2 { FREE } else { FAT + i + 1 },
            );
            set(&mut b, 512 + (FAT + i) * 4, DIFAT_SECTOR);
        }
        for i in FAT + 3..SECTORS {
            set(
                &mut b,
                512 + i * 4,
                if [FAT + 3, DATA - 1, SECTORS - 1].contains(&i) {
                    END
                } else {
                    i + 1
                },
            );
        }
        b[DIR + 66] = 5;
        b[DIR + 80..DIR + 96].copy_from_slice(&[
            0x84, 0x10, 0x0c, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46,
        ]);
        set(&mut b, DIR + 116, END);
        for (at, name, first, len) in [
            (DIR + 128, "\u{4840}File", DATA - 8, 4096),
            (DIR + 256, "test.cab", DATA, (SECTORS - DATA) * 512),
        ] {
            for (i, c) in name.encode_utf16().enumerate() {
                b[at + i * 2..at + i * 2 + 2].copy_from_slice(&c.to_le_bytes());
            }
            b[at + 64] = (name.encode_utf16().count() * 2 + 2) as u8;
            b[at + 66] = 2;
            set(&mut b, at + 116, first);
            set(&mut b, at + 120, len);
        }
        b[DIR + 512..].fill(42);
        b
    }
    fn scan_sparse(b: &[u8]) -> Option<Streams> {
        decode_metadata((SECTORS + 1) * 512, |at, out| {
            assert!(at + out.len() <= b.len(), "skipped data read at {at}");
            out.copy_from_slice(&b[at..at + out.len()]);
            Some(())
        })
    }

    #[test]
    fn difat_pages_and_skipped_data() {
        let mut b = sparse();
        let db = scan_sparse(&b).unwrap();
        assert_eq!(db.len(), 1);
        assert_eq!(db["!File"], vec![42; 4096]);
        set(&mut b, DIF + 2 * 512 + 508, END);
        assert!(scan_sparse(&b).is_some());
        // Relabel the same stream as a table. Retained bytes must still
        // fit the old package budget, even in a metadata-only decode.
        b[DIR + 256..DIR + 258].copy_from_slice(&0x4840u16.to_le_bytes());
        assert!(scan_sparse(&b).is_none());
    }

    #[test]
    fn difat_duplicates_loops_truncation_and_bad_markers() {
        for (at, value) in [
            (72, 1),
            (68, SECTORS),
            (DIF + 508, FAT),
            (DIF + 2 * 512 + 508, FAT),
            (DIF, 1),
            (DIF, FAT),
            (DIF, SECTORS),
            (512 + 4 * FAT, FAT_SECTOR),
            (512, FREE),
            (512 + 4 * DATA, END),
            (512 + 4 * DATA, DATA),
            (512 + 4 * DATA, DATA - 1),
        ] {
            let mut b = sparse();
            set(&mut b, at, value);
            assert!(
                scan_sparse(&b).is_none(),
                "unexpected success {at} = {value}"
            );
        }
    }

    #[test]
    fn failed_read_never_yields_a_partial_map() {
        let b = sparse();
        for stop in [0, 512, DIF, DIR, DIR + 512] {
            assert!(decode_metadata((SECTORS + 1) * 512, |at, out| {
                if at == stop {
                    return None;
                }
                out.copy_from_slice(&b[at..at + out.len()]);
                Some(())
            })
            .is_none());
        }
    }

    fn map_sparse(b: &[u8], name: &str) -> Option<Stream> {
        open_stream(
            (SECTORS + 1) * 512,
            &mut |at, out| {
                assert!(at + out.len() <= DIR + 512, "stream payload read at open");
                out.copy_from_slice(&b[at..at + out.len()]);
                Some(())
            },
            name,
        )
    }

    #[test]
    fn large_stream_coalesces_reads_and_checks_last_partial_sector() {
        let mut b = sparse();
        let size = (SECTORS - DATA) * 512 - 47;
        set(&mut b, DIR + 256 + 120, size);
        let s = map_sparse(&b, "test.cab").unwrap();
        assert_eq!(s.len, size);
        assert_eq!(s.extents.len(), 1);
        let mut calls = Vec::new();
        let mut buf = vec![0; 65536];
        let mut reader = |at: usize, out: &mut [u8]| {
            calls.push((at, out.len()));
            Some(())
        };
        s.read_at(&mut reader, size - buf.len(), &mut buf).unwrap();
        s.read_at(&mut reader, size, &mut []).unwrap();
        assert!(s.read_at(&mut reader, size, &mut buf[..1]).is_none());
        assert!(s.read_at(&mut reader, usize::MAX, &mut buf).is_none());
        assert_eq!(calls, [((DATA + 1) * 512 + size - buf.len(), buf.len())]);
        assert!(map_sparse(&b, "missing").is_none());
        // A later stream must not alias sectors already claimed by this one.
        set(&mut b, DIR + 256 + 116, DATA - 1);
        assert!(map_sparse(&b, "!File").is_none());
    }

    #[test]
    fn fragmented_stream_preserves_order_and_stops_on_io_error() {
        let mut b = sparse();
        // Reorder the first four sectors as [2,3,0,1], then the rest.
        set(&mut b, DIR + 256 + 116, DATA + 2);
        set(&mut b, 512 + (DATA + 3) * 4, DATA);
        set(&mut b, 512 + (DATA + 1) * 4, DATA + 4);
        let s = map_sparse(&b, "test.cab").unwrap();
        let at = (DATA + 1) * 512;
        let mut calls = Vec::new();
        let mut buf = [0; 1538];
        s.read_at(
            &mut |offset, part| {
                calls.push((offset, part.len()));
                part.fill(calls.len() as u8);
                Some(())
            },
            513,
            &mut buf,
        )
        .unwrap();
        assert_eq!(calls, [(at + 1537, 511), (at, 1024), (at + 2048, 3)]);
        assert_eq!(buf[510], 1);
        assert_eq!(buf[511], 2);
        assert_eq!(buf[1535], 3);
        s.read_at(
            &mut |offset, part| {
                assert_eq!((offset, part.len()), (at, 9));
                Some(())
            },
            1024,
            &mut buf[..9],
        )
        .unwrap();
        let mut count = 0;
        assert!(s
            .read_at(
                &mut |_, _| {
                    count += 1;
                    (count == 1).then_some(())
                },
                513,
                &mut buf
            )
            .is_none());
        assert_eq!(count, 2);
    }
}

#[cfg(test)]
mod package_tests {
    /// Tables, plan and cabinet of a package with storages inside, such as
    /// LibreOffice's, which has a transform for each language.
    #[test]
    #[ignore = "WXE_TEST_STORAGES_MSI points at a real package"]
    fn package_with_storages() {
        use std::os::unix::fs::FileExt;
        let file = std::fs::File::open(std::env::var("WXE_TEST_STORAGES_MSI").unwrap()).unwrap();
        let size = file.metadata().unwrap().len() as usize;
        let mut read = |at: usize, out: &mut [u8]| file.read_exact_at(out, at as u64).ok();
        let db = super::decode_metadata(size, &mut read).expect("tables");
        let rows = crate::msi::table_rows(&db, "File").expect("File table");
        crate::msi::preview_tables(&db, "", |p| assert!(!p.features.is_empty())).expect("plan");
        let payload = crate::msi::stream::stage(size, &mut read, usize::MAX, |_| Some(())).expect("cabinet");
        assert_eq!(payload.files.len(), rows);
    }
}
