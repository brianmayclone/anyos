//! Where the changes to the live system can be saved: in the unused part of
//! the stick, or in a file on another disk. This runs before anything is
//! mounted, and only looks at a volume, so that every other one stays as it is.
use super::*;
use crate::drivers::storage::blockdev::BlockDevice;

/// Type of the partition, "data without a file system". No system offers to
/// format or mount it.
const PARTITION: u8 = 0xDA;
const FILE: &str = "anyos-live.img";
/// Attributes of directories, symbolic and hard links
const NO_FILE: u16 = 0x0010 | 0x0400 | 0x0800;
/// Less is of no use, and the rest of a stick with only this can stay empty.
const MIN_SECTORS: u32 = (256 << 20) / 512;
const MAX_ROOT: usize = 8 << 20;
const MAX_EXTENTS: usize = 4096;

/// The place that an earlier start has prepared on the stick.
pub(crate) fn on_stick(dev: &BlockDevice) -> Option<Vec<Extent>> {
    let mut mbr = [0; 512];
    (dev.read_sector(0, &mut mbr) && mbr[446 + 16 + 4] == PARTITION).then(|| {
        let (lba, count) = (u32_at(&mbr, 446 + 16 + 8), u32_at(&mbr, 446 + 16 + 12));
        let inside = u64::from(lba) + u64::from(count) <= dev.size_sectors && lba != 0;
        inside.then(|| vec![Extent { lba, blocks: count / SECTORS }])
    })?
}

/// Where a new partition fits: behind the image, if there is no other one.
fn unused(mbr: &[u8], image: u32, disk: u64) -> Option<(u32, u32)> {
    if mbr[446 + 16..510].iter().any(|&byte| byte != 0) {
        return None;
    }
    let start = image.checked_next_multiple_of(2048)?;
    let end = disk.min(u64::from(u32::MAX)) as u32;
    let count = end.checked_sub(start)?.min(MAX_STORE_BLOCKS * SECTORS) / 2048 * 2048;
    (count >= MIN_SECTORS).then_some((start, count))
}

/// Use the part of the stick behind the image, `image` sectors long.
pub(crate) fn prepare_stick(dev: &BlockDevice, image: u32) -> Option<Vec<Extent>> {
    let mut mbr = [0; 512];
    if !dev.read_sector(0, &mut mbr) {
        return None;
    }
    let (lba, count) = unused(&mbr, image, dev.size_sectors)?;
    let mut header = [0; 512];
    header[..8].copy_from_slice(NEW_STORE_MAGIC);
    let entry = &mut mbr[446 + 16..446 + 32];
    entry[..8].copy_from_slice(&[0, 0xfe, 0xff, 0xff, PARTITION, 0xfe, 0xff, 0xff]);
    entry[8..12].copy_from_slice(&lba.to_le_bytes());
    entry[12..].copy_from_slice(&count.to_le_bytes());
    // The partition appears only when its content is valid.
    let done = disk_write(dev.disk_id, lba, &header)
        && crate::drivers::storage::flush_disk_now(dev.disk_id)
        && disk_write(dev.disk_id, 0, &mbr)
        && crate::drivers::storage::flush_disk_now(dev.disk_id);
    done.then(|| vec![Extent { lba, blocks: count / SECTORS }])
}

/// The file on the first volume that has one, with its disk
pub(crate) fn in_file(medium: Option<u8>) -> Option<(u8, Vec<Extent>)> {
    let devices = blockdev::list_devices();
    devices
        .iter()
        .filter(|dev| Some(dev.disk_id) != medium && dev.size_sectors != 0)
        .filter(|dev| dev.partition.is_some() || !devices.iter().any(|d| d.disk_id == dev.disk_id && d.partition.is_some()))
        .find_map(|dev| {
            let base = u32::try_from(dev.start_lba).ok()?;
            let mut extents = find_file(dev.size_sectors, &mut |lba, buf| {
                dev.read_sectors(lba, (buf.len() / 512) as u32, buf)
            })?;
            for extent in &mut extents {
                extent.lba = extent.lba.checked_add(base)?;
            }
            crate::serial_println!("  Live system: {} on {}", FILE, dev.name());
            Some((dev.disk_id, extents))
        })
}

/// A volume in exFAT, as far as it is needed to find the file
struct Reader<'a> {
    read: &'a mut dyn FnMut(u32, &mut [u8]) -> bool,
    fat: u32,
    heap: u32,
    clusters: u32,
    /// Sectors of a cluster
    size: u32,
}

impl Reader<'_> {
    fn sector(&self, cluster: u32) -> Option<u32> {
        let index = cluster.checked_sub(2).filter(|&index| index < self.clusters)?;
        self.heap.checked_add(index.checked_mul(self.size)?)
    }

    fn next(&mut self, cluster: u32) -> Option<u32> {
        let mut sector = [0; 512];
        (self.read)(self.fat + cluster / 128, &mut sector).then(|| u32_at(&sector, cluster as usize % 128 * 4))
    }
}

/// The file in the root directory of the volume. It counts only if it belongs
/// to root and nobody else can write it: on a computer with several users, the
/// others must not be able to change the system that somebody starts later.
fn find_file(sectors: u64, read: &mut dyn FnMut(u32, &mut [u8]) -> bool) -> Option<Vec<Extent>> {
    let mut boot = [0; 512];
    if !read(0, &mut boot) || &boot[3..11] != b"EXFAT   " || boot[108] != 9 || !(3..=16).contains(&boot[109]) {
        return None;
    }
    let mut volume = Reader {
        read,
        fat: u32_at(&boot, 80),
        heap: u32_at(&boot, 88),
        clusters: u32_at(&boot, 92),
        size: 1 << boot[109],
    };
    let end = u64::from(volume.heap) + u64::from(volume.clusters) * u64::from(volume.size);
    let fat_end = u64::from(volume.fat) + (u64::from(volume.clusters) + 2).div_ceil(128);
    if end > sectors || end > u64::from(u32::MAX) || fat_end > u64::from(volume.heap) {
        return None;
    }
    let mut cluster = u32_at(&boot, 96);
    let mut root = Vec::new();
    while let Some(sector) = volume.sector(cluster) {
        let at = root.len();
        if at + volume.size as usize * 512 > MAX_ROOT {
            return None;
        }
        root.resize(at + volume.size as usize * 512, 0);
        if !(volume.read)(sector, &mut root[at..]) {
            return None;
        }
        cluster = volume.next(cluster)?;
    }
    let entry = |i: usize| root.get(i * 32..i * 32 + 32);
    let mut at = 0;
    while let Some(file) = entry(at) {
        if file[0] == 0 {
            break;
        }
        let first = at;
        at += 1;
        if file[0] != 0x85 {
            continue;
        }
        let stream = entry(first + 1).filter(|stream| stream[0] == 0xC0)?;
        at = first + 1 + file[1] as usize;
        let names = (first + 2..at).map_while(entry).take_while(|name| name[0] == 0xC1);
        let units = names.flat_map(|name| name[2..].chunks_exact(2)).map(|c| u16::from_le_bytes([c[0], c[1]]));
        if !units.take(stream[3] as usize).eq(FILE.encode_utf16()) {
            continue;
        }
        let u16_at = |at: usize| u16::from_le_bytes([file[at], file[at + 1]]);
        // The lower bits are the rights of the group and of all others. A file
        // of another system has no rights at all.
        let mode = u16_at(10);
        let private = u16_at(6) == 0 && mode != 0 && mode & 0xFF == 0;
        if u16_at(4) & NO_FILE != 0 || !private {
            crate::serial_println!("  Live system: {} does not belong to root alone", FILE);
            return None;
        }
        let size = u64::from(u32_at(stream, 24)) | u64::from(u32_at(stream, 28)) << 32;
        let count = u32::try_from(size / (u64::from(volume.size) * 512)).ok()?;
        return extents(&mut volume, u32_at(stream, 20), count, stream[1] & 2 != 0);
    }
    None
}

fn extents(volume: &mut Reader, first: u32, count: u32, contiguous: bool) -> Option<Vec<Extent>> {
    let blocks = volume.size / SECTORS;
    if contiguous {
        volume.sector(first.checked_add(count.checked_sub(1)?)?)?;
        return Some(vec![Extent { lba: volume.sector(first)?, blocks: count.checked_mul(blocks)? }]);
    }
    let mut extents: Vec<Extent> = Vec::new();
    let mut cluster = first;
    // One look at a sector of the FAT is enough for all of its clusters.
    let mut table = (u32::MAX, [0; 512]);
    for _ in 0..count {
        let lba = volume.sector(cluster)?;
        let full = extents.len() == MAX_EXTENTS;
        match extents.last_mut() {
            Some(last) if last.lba + last.blocks * SECTORS == lba => last.blocks += blocks,
            _ if full => return None,
            _ => extents.push(Extent { lba, blocks }),
        }
        if table.0 != cluster / 128 {
            table.0 = cluster / 128;
            if !(volume.read)(volume.fat + table.0, &mut table.1) {
                return None;
            }
        }
        cluster = u32_at(&table.1, cluster as usize % 128 * 4);
    }
    Some(extents)
}

/// A small volume with the file, whose clusters are 2 to 5 and 9 to 10
#[cfg(feature = "kunit")]
pub(crate) fn test(ctx: &mut crate::kunit::TestContext) {
    const FAT: u32 = 24;
    const HEAP: u32 = 32;
    fn volume(uid: u16, mode: u16, attributes: u16, contiguous: bool) -> Vec<u8> {
        let mut data = vec![0; (HEAP as usize + 64 * 8) * 512];
        data[3..11].copy_from_slice(b"EXFAT   ");
        for (at, value) in [(80, FAT), (84, 1), (88, HEAP), (92, 64), (96, 20)] {
            data[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        data[108] = 9;
        data[109] = 3;
        let mut link = |cluster: usize, next: u32| {
            let at = FAT as usize * 512 + cluster * 4;
            data[at..at + 4].copy_from_slice(&next.to_le_bytes());
        };
        for (cluster, next) in [(2, 3), (3, 4), (4, 5), (5, 9), (9, 10), (10, u32::MAX), (20, u32::MAX)] {
            link(cluster, next);
        }
        let mut set = vec![0u8; 5 * 32];
        set[0] = 0x81; // something before it
        set[32] = 0x85;
        set[33] = 2;
        set[36..38].copy_from_slice(&attributes.to_le_bytes());
        set[38..40].copy_from_slice(&uid.to_le_bytes());
        set[42..44].copy_from_slice(&mode.to_le_bytes());
        set[64] = 0xC0;
        set[65] = if contiguous { 3 } else { 1 };
        set[67] = FILE.len() as u8;
        set[84..88].copy_from_slice(&2u32.to_le_bytes());
        set[88..92].copy_from_slice(&(6 * 4096u32).to_le_bytes());
        set[96] = 0xC1;
        for (i, unit) in FILE.encode_utf16().enumerate() {
            set[98 + i * 2..100 + i * 2].copy_from_slice(&unit.to_le_bytes());
        }
        let root = (HEAP as usize + 18 * 8) * 512;
        data[root..root + set.len()].copy_from_slice(&set);
        data
    }
    let find = |data: &[u8]| {
        find_file(data.len() as u64 / 512, &mut |lba, buf| {
            let from = lba as usize * 512;
            data.get(from..from + buf.len()).map(|data| buf.copy_from_slice(data)).is_some()
        })
    };
    let run = |lba, blocks| Extent { lba, blocks };
    ctx.expect_eq(find(&volume(0, 0xF00, 0x20, false)), Some(vec![run(32, 4), run(32 + 7 * 8, 2)]), "file in two parts");
    ctx.expect_eq(find(&volume(0, 0x8300, 0x20, true)), Some(vec![run(32, 6)]), "file in one part");
    ctx.expect_eq(find(&volume(1000, 0xF00, 0x20, true)), None, "file of a user");
    ctx.expect_eq(find(&volume(0, 0xF33, 0x20, true)), None, "file that everybody can write");
    ctx.expect_eq(find(&volume(0, 0, 0x20, true)), None, "file without rights");
    ctx.expect_eq(find(&volume(0, 0xF00, 0x10, true)), None, "directory");
    let mut beyond = volume(0, 0xF00, 0x20, true);
    let at = (HEAP as usize + 18 * 8) * 512 + 84;
    beyond[at] = 63;
    ctx.expect_eq(find(&beyond), None, "file beyond the end of the volume");
    beyond.truncate(2000);
    ctx.expect_eq(find(&beyond), None, "volume beyond the end of the disk");

    let mut mbr = [0; 512];
    ctx.expect_eq(unused(&mbr, 5000, 1 << 21), Some((6144, (1 << 21) - 6144)), "space behind the image");
    ctx.expect_eq(unused(&mbr, 5000, 6144 + 2048), None, "too little space");
    mbr[446 + 32 + 4] = 7;
    ctx.expect_eq(unused(&mbr, 5000, 1 << 21), None, "another partition");
}
