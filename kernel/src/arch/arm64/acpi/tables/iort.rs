//! IORT revisions 3 and 5. References are absolute offsets from the table origin,
//! mapping array offsets are relative to the containing node.
use super::{header, mmio, u16_at, u32_at, u64_at, Msi, Vec};

pub(super) struct Routing {
    pub(super) coherent: bool,
    pub(super) smmu: bool,
    pub(super) maps: Vec<Msi>,
}

fn mappings(node: &[u8], start: usize) -> Option<&[u8]> {
    let count = u32_at(node, 8)? as usize;
    if !(1..=256).contains(&count) || u32_at(node, 12)? as usize != start
        || node.len() != start + count * 20
    {
        return None;
    }
    node.get(start..)
}

fn routes(entries: &[u8], its: u32, smmu: Option<u32>) -> Option<Vec<Msi>> {
    let mut result = Vec::new();
    for entry in entries.chunks_exact(20) {
        let first = u32_at(entry, 0)?;
        // ID Count is the inclusive difference between the last and first IDs.
        let count = u32_at(entry, 4)?.checked_add(1)?;
        let end = first.checked_add(count)?;
        let device = u32_at(entry, 8)?;
        let target = u32_at(entry, 12)?;
        if end > 65536 || device.checked_add(count)? > 65536
            || (target != its && Some(target) != smmu) || u32_at(entry, 16)? != 0
        {
            return None;
        }
        result.push(Msi { first, end, device });
    }
    result.sort_unstable_by_key(|m| m.first);
    if result.windows(2).any(|p| p[0].end > p[1].first) {
        return None;
    }
    Some(result)
}

pub(super) fn parse(b: &[u8], its_id: Option<u32>, first: u8, last: u8) -> Option<Routing> {
    header(b, b"IORT", 48)?;
    let count = u32_at(b, 36)?;
    if !matches!(b[8], 3 | 5) || !(1..=3).contains(&count) || u32_at(b, 40)? != 48 || u32_at(b, 44)? != 0 {
        return None;
    }
    let mut pos = 48;
    let (mut its, mut root, mut smmu) = (None, None, None);
    let mut identifiers = Vec::new();
    for _ in 0..count {
        let rest = b.get(pos..)?;
        let length = u16_at(rest, 1)? as usize;
        let node = rest.get(..length)?;
        let id = u32_at(node, 4)?;
        if identifiers.contains(&id) {
            return None;
        }
        identifiers.push(id);
        match (node[0], node[3]) {
            (0, 1) if its.is_none() => {
                if length != 24 || u64_at(node, 8)? != 0 || u32_at(node, 16)? != 1
                    || u32_at(node, 20)? != its_id?
                {
                    return None;
                }
                its = Some(pos as u32);
            }
            (2, 3) if root.is_none() => {
                let entries = match its_id {
                    Some(_) => mappings(node, 36)?,
                    // Without an ITS no message of a device has a target.
                    None if length == 36 && u32_at(node, 8)? == 0 => &[],
                    None => return None,
                };
                let cca = u32_at(node, 16)?;
                // No ATS, PASID, translated DMA or nonzero PCI segments.
                if cca > 1 || u32_at(node, 24)? != 0 || u32_at(node, 28)? != 0
                    || !(32..=64).contains(&node[32]) || node[33..36] != [0; 3]
                {
                    return None;
                }
                root = Some((cca == 1, entries));
            }
            (4, 4) if smmu.is_none() => {
                let entries = mappings(node, 68)?;
                mmio(u64_at(node, 16)?, 0x20000, 65536)?;
                smmu = Some((pos as u32, entries));
            }
            _ => return None,
        }
        pos += length;
    }
    if pos != b.len() {
        return None;
    }
    let (coherent, entries) = root?;
    if its_id.is_none() && smmu.is_none() {
        return Some(Routing { coherent, smmu: false, maps: Vec::new() });
    }
    let its = its?;
    let mut maps = routes(entries, its, smmu.map(|(offset, _)| offset))?;
    if let Some((_, translations)) = smmu {
        // QEMU can route only a subset of RIDs through the IOMMU. Until
        // translation is supported, never pass through even the other RIDs.
        routes(translations, its, None)?;
        return Some(Routing { coherent, smmu: true, maps: Vec::new() });
    }

    // Reject holes in the advertised requester range and aliased ITS IDs.
    let mut next = u32::from(first) << 8;
    for m in &maps {
        if m.first > next {
            break;
        }
        next = next.max(m.end);
    }
    if next < (u32::from(last) + 1) << 8 {
        return None;
    }
    maps.sort_unstable_by_key(|m| m.device);
    if maps.windows(2).any(|p| p[0].device + (p[0].end - p[0].first) > p[1].device) {
        return None;
    }
    maps.sort_unstable_by_key(|m| m.first);
    Some(Routing { coherent, smmu: false, maps })
}
