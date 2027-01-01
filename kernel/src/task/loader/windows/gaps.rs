//! Large parts of a shared library that stay in the file until a program
//! touches them. The loader keeps all other bytes in one piece.
use super::*;

/// Smaller sections are read at once.
const LEAST: u32 = 256 << 10;
const MOST: usize = 3;
const WRITE: u32 = 0x8000_0000;
/// Data directories that the loader itself reads or writes: exports, imports,
/// relocations, TLS, load configuration, bound imports, import addresses and
/// delayed imports. What they point to is often close to them, so a section
/// with one of them is loaded as a whole.
const READ_HERE: [usize; 8] = [0, 1, 5, 9, 10, 11, 12, 13];
/// The header of the .NET runtime. Only its own pages are loaded: in compiled
/// .NET libraries it stands in front of the code.
const RUNTIME: usize = 14;
/// The manifest of a program says which rights it needs, see approval.rs.
const RESOURCES: usize = 2;

/// Ranges of whole pages in the image, in order. Unused ones are empty.
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Gaps([(u32, u32); MOST]);

impl Gaps {
    pub(super) fn iter(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.0.iter().copied().filter(|gap| gap.0 < gap.1)
    }

    pub(super) fn is_empty(&self) -> bool {
        self.iter().next().is_none()
    }

    pub(super) fn bytes(&self) -> usize {
        self.iter().map(|gap| (gap.1 - gap.0) as usize).sum()
    }

    /// Is this address among what is not loaded?
    pub(super) fn contains(&self, rva: u32) -> bool {
        self.iter().any(|gap| gap.0 <= rva && rva < gap.1)
    }

    /// Where these bytes of the image are in what is loaded.
    pub(super) fn place(&self, rva: u32, len: usize) -> Option<usize> {
        let end = rva as usize + len;
        let mut skipped = 0;
        for gap in self.iter() {
            if end <= gap.0 as usize {
                break;
            }
            if rva < gap.1 {
                return None;
            }
            skipped += gap.1 - gap.0;
        }
        Some((rva - skipped) as usize)
    }

    /// The loaded parts of a range of pages: start and end in the image.
    pub(super) fn between(&self, start: u32, end: u32) -> impl Iterator<Item = (u32, u32)> + '_ {
        let mut at = start;
        self.iter().chain(core::iter::once((end, end))).filter_map(move |gap| {
            let part = (at, gap.0.min(end));
            at = at.max(gap.1);
            (part.0 < part.1).then_some(part)
        })
    }

    /// The gap within a section, whose end is that of its last page.
    pub(super) fn within(&self, start: u32, end: u32) -> Option<(u32, u32)> {
        self.iter().find(|gap| start <= gap.0 && gap.1 <= end)
    }

    /// The largest sections that nobody writes and the loader does not need,
    /// one part of each.
    /// `head` begins with all headers.
    pub(super) fn choose(head: &[u8], info: &PeImageInfo) -> Self {
        Self::find(head, info).unwrap_or_default()
    }

    fn find(head: &[u8], info: &PeImageInfo) -> Option<Self> {
        let optional = read_u32(head, 0x3c).ok()? as usize + 24;
        let count = read_u32(head, optional + 108).ok()?;
        let mut needed = [(0u32, 0u32); READ_HERE.len() + 1];
        for (range, directory) in needed.iter_mut().zip(READ_HERE.into_iter().chain([RESOURCES])) {
            if directory < count as usize && !(info.is_dll && directory == RESOURCES) {
                *range = read_data_dir(head, optional + 112, count, directory).ok()?;
            }
        }
        let runtime = if RUNTIME < count as usize { read_data_dir(head, optional + 112, count, RUNTIME).ok()? } else { (0, 0) };
        let mut found = Vec::new();
        for i in 0..info.section_count as usize {
            let section = parse_section(head, info.sections_offset + i * 40).ok()?;
            let start = section.virtual_address;
            let end = start.checked_add(section.virtual_size.max(section.raw_size))?.checked_next_multiple_of(PAGE_SIZE as u32)?;
            let next = if i + 1 < info.section_count as usize {
                parse_section(head, info.sections_offset + (i + 1) * 40).ok()?.virtual_address
            } else {
                info.size_of_image.checked_next_multiple_of(PAGE_SIZE as u32)?
            };
            let used = needed.iter().any(|&(rva, size)| rva != 0 && rva < end && start < rva.saturating_add(size.max(1)));
            if section.characteristics & WRITE == 0 && section.raw_size >= LEAST && start % PAGE_SIZE as u32 == 0
                && end == next && !used
            {
                found.extend(largest_without(start, end, runtime).filter(|gap| gap.1 - gap.0 >= LEAST));
            }
        }
        found.sort_unstable_by_key(|gap| core::cmp::Reverse(gap.1 - gap.0));
        found.truncate(MOST);
        found.sort_unstable();
        let mut gaps = Self::default();
        gaps.0[..found.len()].copy_from_slice(&found);
        Some(gaps)
    }
}

/// The larger part of these pages in front of or behind the pages of `needed`.
fn largest_without(start: u32, end: u32, needed: (u32, u32)) -> Option<(u32, u32)> {
    let page = PAGE_SIZE as u32;
    let first = needed.0 / page * page;
    let last = needed.0.checked_add(needed.1.max(1))?.checked_next_multiple_of(page)?;
    if needed.0 == 0 || last <= start || end <= first {
        return Some((start, end));
    }
    let (front, back) = ((start, first.max(start)), (last.min(end), end));
    Some(if front.1 - front.0 > back.1 - back.0 { front } else { back })
}

/// Can the loader read all that it needs without the gaps? Linkers may put
/// names and tables anywhere, not only next to their directory.
pub(super) fn sufficient(data: &[u8], info: &PeImageInfo) -> bool {
    imports(data, info).is_some() && exports(data, info).is_some() && tls(data, info).is_some()
        && (info.is_dll || resources(data, info))
}

fn resources(data: &[u8], info: &PeImageInfo) -> bool {
    let (rva, size) = info.resources;
    rva == 0 || size == 0 || rva_to_file_offset(data, info, rva, size as usize).is_some()
}

fn imports(data: &[u8], info: &PeImageInfo) -> Option<()> {
    if info.import_rva == 0 || info.import_size == 0 {
        return Some(());
    }
    let word = |rva: u32| read_u32(data, rva_to_file_offset(data, info, rva, 4)?).ok();
    for i in 0..MAX_IMPORT_DESCRIPTORS as u32 {
        let entry = info.import_rva.checked_add(i * 20)?;
        let (lookup, name, addresses) = (word(entry)?, word(entry + 12)?, word(entry + 16)?);
        if (lookup, name, addresses) == (0, 0, 0) {
            return Some(());
        }
        rva_to_file_offset(data, info, name, 1)?;
        let names = if lookup != 0 { lookup } else { addresses };
        for n in 0..MAX_IMPORTS_PER_DLL as u32 {
            let at = rva_to_file_offset(data, info, names.checked_add(n * 8)?, 8)?;
            let thunk = read_u64(data, at).ok()?;
            if thunk == 0 {
                break;
            }
            // The address of the function is written there.
            rva_to_file_offset(data, info, addresses.checked_add(n * 8)?, 8)?;
            if thunk & IMAGE_ORDINAL_FLAG64 == 0 {
                rva_to_file_offset(data, info, u32::try_from(thunk).ok()?, 3)?;
            }
        }
    }
    None
}

fn exports(data: &[u8], info: &PeImageInfo) -> Option<()> {
    if info.export_rva == 0 || info.export_size == 0 {
        return Some(());
    }
    // Forwarders lie within the directory.
    rva_to_file_offset(data, info, info.export_rva, info.export_size as usize)?;
    let at = rva_to_file_offset(data, info, info.export_rva, 40)?;
    let word = |offset: usize| read_u32(data, at + offset).ok();
    let (functions, names) = (word(20)? as usize, word(24)? as usize);
    if functions > MAX_EXPORTS_PER_DLL || names > MAX_EXPORTS_PER_DLL {
        return None;
    }
    rva_to_file_offset(data, info, word(28)?, functions * 4)?;
    if names == 0 {
        return Some(());
    }
    rva_to_file_offset(data, info, word(36)?, names * 2)?;
    let list = rva_to_file_offset(data, info, word(32)?, names * 4)?;
    (0..names).all(|i| {
        read_u32(data, list + i * 4).is_ok_and(|name| rva_to_file_offset(data, info, name, 1).is_some())
    }).then_some(())
}

fn tls(data: &[u8], info: &PeImageInfo) -> Option<()> {
    if info.tls_rva == 0 {
        return Some(());
    }
    let at = rva_to_file_offset(data, info, info.tls_rva, 40)?;
    let word = |offset: usize| read_u64(data, at + offset).ok();
    let place = |address: u64, len: usize| {
        rva_to_file_offset(data, info, u32::try_from(address.checked_sub(info.image_base)?).ok()?, len)
    };
    let (start, end, mut list) = (word(0)?, word(8)?, word(24)?);
    if start != end {
        place(start, usize::try_from(end.checked_sub(start)?).ok()?)?;
    }
    for _ in 0..=64 {
        if list == 0 || read_u64(data, place(list, 8)?).ok()? == 0 {
            return Some(());
        }
        list += 8;
    }
    None
}

#[cfg(feature = "kunit")]
pub(crate) fn test(ctx: &mut crate::kunit::TestContext) {
    let gaps = Gaps([(0x1000, 0x5000), (0x8000, 0x9000), (0, 0)]);
    ctx.expect_true(!gaps.is_empty() && Gaps::default().is_empty() && gaps.bytes() == 0x5000, "size of the gaps");
    ctx.expect_true(gaps.place(0xff8, 8) == Some(0xff8), "in front of a gap");
    ctx.expect_true(gaps.place(0xff9, 8).is_none() && gaps.place(0x1000, 1).is_none(), "into a gap");
    ctx.expect_true(gaps.place(0x4fff, 1).is_none() && gaps.place(0, 0x6000).is_none(), "the end of a gap and across one");
    ctx.expect_true(gaps.place(0x5000, 0x3000) == Some(0x1000) && gaps.place(0x9000, 4) == Some(0x4000), "behind gaps");
    ctx.expect_true(gaps.contains(0x1000) && !gaps.contains(0x5000), "addresses in gaps");
    let parts: Vec<_> = gaps.between(0, 0xa000).collect();
    ctx.expect_true(parts == [(0, 0x1000), (0x5000, 0x8000), (0x9000, 0xa000)], "what is loaded");
    let parts: Vec<_> = gaps.between(0x2000, 0x6000).collect();
    ctx.expect_true(parts == [(0x5000, 0x6000)], "what is loaded of a part");
    ctx.expect_true(gaps.between(0x1000, 0x5000).next().is_none(), "nothing is loaded within a gap");
    ctx.expect_true(gaps.within(0, 0x6000) == Some((0x1000, 0x5000)) && gaps.within(0x2000, 0x8000).is_none(), "the gap of a section");
    let part = |needed| largest_without(0x4000, 0x9000, needed);
    ctx.expect_true(part((0, 0)) == Some((0x4000, 0x9000)) && part((0x9000, 8)) == Some((0x4000, 0x9000)), "nothing needed there");
    ctx.expect_true(part((0x4410, 0x48)) == Some((0x5000, 0x9000)), "the runtime header in front of the code");
    ctx.expect_true(part((0x7ffc, 8)) == Some((0x4000, 0x7000)), "a header across two pages behind the code");
    ctx.expect_true(part((0x3000, 0x9000)).is_some_and(|gap| gap.0 >= gap.1), "all of it needed");
    ctx.expect_true(Gaps::default().between(0, 0x3000).eq([(0, 0x3000)]), "all is loaded without gaps");
}
