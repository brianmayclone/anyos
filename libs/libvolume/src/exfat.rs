//! Offline exFAT resizer. Preserve physical LBAs wherever possible. Only
//! clusters outside the new heap and those covered by a growing bitmap move.
//! All active directory sets and the allocation bitmap must agree exactly.
use super::*;
use table::Part;

const BAD: &str = "Invalid or unsupported exFAT structure. Check the volume first.";
const FULL: &str = "The files and metadata do not fit at this size.";
const MAX_CLUSTERS: u32 = 4 * 1024 * 1024;
const MAX_STREAMS: usize = 65536;
const EOC: u32 = u32::MAX;

pub(crate) fn boot_checksum(v: &[u8]) -> u32 {
    let mut sum = 0u32;
    for (i, b) in v[..11 * 512].iter().enumerate() {
        if !matches!(i, 106 | 107 | 112) {
            sum = sum.rotate_right(1).wrapping_add(*b as u32);
        }
    }
    sum
}

fn valid_boot(v: &[u8]) -> bool {
    let sum = boot_checksum(v);
    v[510..512] == [0x55, 0xaa] && v[11 * 512..].chunks_exact(4).all(|s| u32le(s, 0) == sum)
}

pub(crate) fn set_checksum(entry: &[u8]) -> u16 {
    let mut sum = 0u16;
    for (i, b) in entry.iter().enumerate() {
        if !matches!(i, 2 | 3) {
            sum = sum.rotate_right(1).wrapping_add(*b as u16);
        }
    }
    sum
}

struct Heap {
    start: u64,
    count: u32,
    spc: u64,
    fat: Vec<u8>,
}
impl Heap {
    fn lba(&self, c: u32) -> u64 {
        self.start + (c - 2) as u64 * self.spc
    }
    fn cluster_bytes(&self) -> usize {
        self.spc as usize * SECTOR
    }
    fn clusters(
        &self,
        first: u32,
        size: Option<u64>,
        linear: bool,
        owners: &mut [u8],
    ) -> Result<Vec<u32>> {
        let needed = size.map(|bytes| bytes.div_ceil(self.cluster_bytes() as u64));
        if needed == Some(0) && first == 0 {
            return Ok(Vec::new());
        }
        let mut chain = Vec::new();
        let mut c = first;
        loop {
            if c < 2 || c >= self.count + 2 || owners[c as usize] != 0 {
                return Err(BAD);
            }
            owners[c as usize] = 1;
            chain.push(c);
            if linear {
                if needed == Some(chain.len() as u64) {
                    break;
                }
                c += 1;
            } else {
                c = u32le(&self.fat, c as usize * 4);
                if c >= 0xffff_fff8 {
                    break;
                }
            }
        }
        if needed.is_some_and(|n| n != chain.len() as u64) {
            return Err(BAD);
        }
        Ok(chain)
    }
    fn contents(&self, d: &impl Disk, chain: &[u32], budget: &mut usize) -> Result<Vec<u8>> {
        let n = chain
            .len()
            .checked_mul(self.cluster_bytes())
            .ok_or(MEMORY)?;
        *budget = budget.checked_sub(n).ok_or(MEMORY)?;
        let mut bytes = vec![0; n];
        for (c, b) in chain
            .iter()
            .zip(bytes.chunks_exact_mut(self.cluster_bytes()))
        {
            d.read(self.lba(*c), b)?;
        }
        Ok(bytes)
    }
}
enum Data {
    File,
    Directory(Vec<u8>),
    Bitmap,
}
struct Stream {
    parent: usize,
    offset: usize,
    chain: Vec<u32>,
    data: Data,
}

fn scan(d: &impl Disk, heap: &Heap, root: u32) -> Result<(Vec<Stream>, Vec<u8>)> {
    let mut used = vec![0; heap.count as usize + 2];
    let chain = heap.clusters(root, None, false, &mut used)?;
    let mut streams = vec![Stream {
        parent: 0,
        offset: 0,
        chain,
        data: Data::Directory(Vec::new()),
    }];
    let mut budget = 16 * 1024 * 1024;
    let mut bitmap = None;
    let mut upcase = false;
    let mut i = 0;
    while i < streams.len() {
        let parent = i;
        i += 1;
        if !matches!(streams[parent].data, Data::Directory(_)) {
            continue;
        }
        let directory = heap.contents(d, &streams[parent].chain, &mut budget)?;
        let mut off = 0;
        while off < directory.len() {
            if streams.len() >= MAX_STREAMS {
                return Err(MEMORY);
            }
            let b = &directory[off..];
            let entry = b[0];
            let offset = off;
            off += 32;
            match entry {
                0 => break,
                1..=0x7f | 0x83 => continue,
                0x81 | 0x82 if parent == 0 => {
                    let bytes = u64le(b, 24);
                    if bytes == 0 {
                        return Err(BAD);
                    }
                    let chain = heap.clusters(u32le(b, 20), Some(bytes), false, &mut used)?;
                    let data = if entry == 0x81 {
                        if bitmap.is_some() || b[1] != 0 || bytes != heap.count.div_ceil(8) as u64 {
                            return Err(BAD);
                        }
                        bitmap = Some(heap.contents(d, &chain, &mut budget)?);
                        Data::Bitmap
                    } else {
                        if upcase || bytes > 131072 {
                            return Err(BAD);
                        }
                        let data = heap.contents(d, &chain, &mut budget)?;
                        let checksum = data[..bytes as usize]
                            .iter()
                            .fold(0u32, |a, b| a.rotate_right(1).wrapping_add(*b as u32));
                        if checksum != u32le(b, 4) {
                            return Err(BAD);
                        }
                        upcase = true;
                        Data::File
                    };
                    streams.push(Stream {
                        parent,
                        offset,
                        chain,
                        data,
                    });
                }
                0x85 => {
                    let n = (b[1] as usize + 1) * 32;
                    if n < 96
                        || n > b.len()
                        || b[32] != 0xc0
                        || b[33] & !3 != 0
                        || b[33] & 1 == 0
                        || b[64..n].chunks_exact(32).any(|s| s[0] != 0xc1)
                        || set_checksum(&b[..n]) != u16le(b, 2)
                    {
                        return Err(BAD);
                    }
                    // A basic-data GUID can also contain a boot volume.
                    // Refuse recognizable system roots even on inactive data
                    // entries. All marker names fit in one filename record.
                    let units = b[35] as usize;
                    if units == 0 || units.div_ceil(15) != n / 32 - 2 {
                        return Err(BAD);
                    }
                    if parent == 0
                        && [
                            "EFI", "boot", "bootmgr", "Windows", "System", "vmlinuz", "grub",
                            "ntldr", "recovery",
                        ]
                        .iter()
                        .any(|name| {
                            name.len() == units
                                && name.bytes().enumerate().all(|(i, c)| {
                                    let ch = u16le(b, 66 + 2 * i);
                                    ch < 128 && (ch as u8).eq_ignore_ascii_case(&c)
                                })
                        })
                    {
                        return Err("System files detected. This volume cannot be resized.");
                    }
                    off = offset + n;
                    let len = u64le(b, 56);
                    if u64le(b, 40) > len {
                        return Err(BAD);
                    }
                    let chain =
                        heap.clusters(u32le(b, 52), Some(len), b[33] & 2 != 0, &mut used)?;
                    let data = if u16le(b, 4) & 0x10 != 0 {
                        if chain.is_empty() || len % heap.cluster_bytes() as u64 != 0 {
                            return Err(BAD);
                        }
                        Data::Directory(Vec::new())
                    } else {
                        Data::File
                    };
                    streams.push(Stream {
                        parent,
                        offset,
                        chain,
                        data,
                    });
                }
                _ => return Err(BAD),
            }
        }
        streams[parent].data = Data::Directory(directory);
    }
    let bitmap = bitmap.ok_or(BAD)?;
    if !upcase {
        return Err(BAD);
    }
    for (bit, seen) in used[2..].iter().enumerate() {
        if *seen != (bitmap[bit / 8] >> (bit % 8)) & 1
            || u32le(&heap.fat, (bit + 2) * 4) == 0xffff_fff7
        {
            return Err(BAD);
        }
    }
    Ok((streams, used))
}

pub fn resize(d: &impl Disk, p: Part, requested: u64, plan: &mut Plan) -> Result<()> {
    if p.sectors < 24
        || p.active
        || p.protected
        || requested > u32::MAX as u64
        || requested < 256
        || p.start
            .checked_add(p.sectors.max(requested))
            .is_none_or(|v| v > d.sectors())
    {
        return Err(BAD);
    }
    let mut boot = read(d, p.start, 24)?;
    let h = &boot[..12 * 512];
    let backup = &boot[12 * 512..];
    if &h[3..11] != b"EXFAT   "
        || h[108] != 9
        || h[109] > 8
        || h[110] != 1
        || u16le(h, 104) != 0x100
        || u16le(h, 106) & 7 != 0
        || !valid_boot(h)
        || !valid_boot(backup)
        || h[..106] != backup[..106]
        || h[108..112] != backup[108..112]
    {
        return Err(BAD);
    }
    let spc = 1u64 << h[109];
    let old_len = u64le(h, 72);
    let fat = u32le(h, 80) as u64;
    let fat_sectors = u32le(h, 84) as u64;
    let heap = u32le(h, 88) as u64;
    let count = u32le(h, 92);
    if old_len > p.sectors
        || (u64le(h, 64) != 0 && u64le(h, 64) != p.start)
        || old_len < heap
        || count == 0
        || count > MAX_CLUSTERS
        || fat < 24
        || fat + fat_sectors > heap
        || (count as u64 + 2) > fat_sectors * 128
        || (old_len - heap) / spc != count as u64
    {
        return Err(BAD);
    }
    if requested == p.sectors && old_len == requested {
        return Err("Size is unchanged.");
    }
    let old = Heap {
        start: p.start + heap,
        count,
        spc,
        fat: read(d, p.start + fat, (count as u64 + 2).div_ceil(128))?,
    };
    let (mut streams, mut used) = scan(d, &old, u32le(h, 96))?;
    let min_fat = (requested.saturating_sub(heap) / spc + 2).div_ceil(128);
    let new_fat = min_fat.max(fat_sectors);
    let shift = (fat + new_fat).saturating_sub(heap).div_ceil(spc);
    let start = heap + shift * spc;
    let total = requested.saturating_sub(start) / spc;
    if total < 16 {
        return Err(FULL);
    }
    if total > MAX_CLUSTERS as u64 {
        return Err(MEMORY);
    }
    let bitmap_bytes = total.div_ceil(8);
    let bitmap_clusters = bitmap_bytes.div_ceil(spc * 512) as usize;
    let new = Heap {
        start: p.start + start,
        spc,
        count: total as u32,
        fat: Vec::new(),
    };
    // Reserve the first contiguous run for the allocation bitmap. Keep all
    // other occupied clusters at their original physical LBA when possible.
    let mut occupied = vec![false; total as usize + 2];
    occupied[..bitmap_clusters + 2].fill(true);
    for stream in &streams {
        if matches!(stream.data, Data::Bitmap) {
            for c in &stream.chain {
                used[*c as usize] = 0;
            }
        }
    }
    let lower = 2 + bitmap_clusters;
    for (c, slot) in occupied.iter_mut().enumerate().skip(lower) {
        *slot = used.get(c + shift as usize) == Some(&1);
    }
    let mut next = lower;
    let mut fat_data = vec![0u8; (total as usize + 2).div_ceil(128) * 512];
    fat_data[..8].copy_from_slice(&old.fat[..8]);
    for i in 0..streams.len() {
        let stream = &mut streams[i];
        if matches!(stream.data, Data::Bitmap) {
            stream.chain = (2..2 + bitmap_clusters as u32).collect();
        } else {
            for c in &mut stream.chain {
                let at = (*c as usize).saturating_sub(shift as usize);
                if (lower..occupied.len()).contains(&at) {
                    *c = at as u32;
                    continue;
                }
                while next < occupied.len() && occupied[next] {
                    next += 1;
                }
                if next >= occupied.len() {
                    return Err(FULL);
                }
                occupied[next] = true;
                if matches!(stream.data, Data::File) {
                    plan.stage(d, new.lba(next as u32), read(d, old.lba(*c), spc)?)?;
                }
                *c = next as u32;
                plan.moved_bytes += spc * 512;
            }
        }
        let first = stream.chain.first().copied().unwrap_or(0);
        let contiguous = stream.chain.windows(2).all(|v| v[0] + 1 == v[1]);
        let parent = stream.parent;
        let off = stream.offset;
        let mut linear = false;
        if i > 0 {
            let Data::Directory(bytes) = &mut streams[parent].data else {
                return Err(BAD);
            };
            let entry = &mut bytes[off..];
            if entry[0] == 0x85 {
                put32(entry, 52, first);
                if !contiguous {
                    entry[33] &= !2;
                }
                linear = entry[33] & 2 != 0;
                let len = (entry[1] as usize + 1) * 32;
                let sum = set_checksum(&entry[..len]);
                put16(entry, 2, sum);
            } else {
                put32(entry, 20, first);
                if entry[0] == 0x81 {
                    put64(entry, 24, bitmap_bytes);
                }
            }
        }
        if !linear {
            let chain = &streams[i].chain;
            for (j, c) in chain.iter().enumerate() {
                put32(
                    &mut fat_data,
                    *c as usize * 4,
                    chain.get(j + 1).copied().unwrap_or(EOC),
                );
            }
        }
    }
    let mut bits = vec![0; new.cluster_bytes() * bitmap_clusters];
    for (i, used) in occupied[2..].iter().enumerate() {
        if *used {
            bits[i / 8] |= 1 << (i % 8);
        }
    }
    plan.stage(d, new.lba(2), bits)?;
    for s in &streams {
        if let Data::Directory(bytes) = &s.data {
            for (c, b) in s.chain.iter().zip(bytes.chunks_exact(new.cluster_bytes())) {
                plan.stage(d, new.lba(*c), b.to_vec())?;
            }
        }
    }
    for (i, chunk) in fat_data.chunks(64 * 1024).enumerate() {
        plan.stage(d, p.start + fat + i as u64 * 128, chunk.to_vec())?;
    }
    put64(&mut boot, 64, p.start);
    put64(&mut boot, 72, requested);
    put32(&mut boot, 84, new_fat as u32);
    put32(&mut boot, 88, start as u32);
    put32(&mut boot, 92, total as u32);
    put32(&mut boot, 96, streams[0].chain[0]);
    boot[112] = 0xff;
    let checksum = boot_checksum(&boot);
    for v in boot[11 * 512..12 * 512].chunks_exact_mut(4) {
        v.copy_from_slice(&checksum.to_le_bytes());
    }
    boot.truncate(12 * 512);
    plan.stage(d, p.start + 12, boot.clone())?;
    plan.stage(d, p.start, boot)
}
