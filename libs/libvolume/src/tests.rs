use super::*;
use std::{fs, process::Command};
use table::Edit;

struct Image {
    bytes: Vec<u8>,
    writes: usize,
    fail: usize,
}
impl Disk for Image {
    fn sectors(&self) -> u64 {
        self.bytes.len() as u64 / 512
    }
    fn read(&self, at: u64, b: &mut [u8]) -> Result<()> {
        let start = at as usize * 512;
        b.copy_from_slice(&self.bytes[start..start + b.len()]);
        Ok(())
    }
    fn write(&mut self, at: u64, b: &[u8]) -> Result<()> {
        let start = at as usize * 512;
        self.writes += 1;
        if self.writes == self.fail {
            self.bytes[start..start + 17].copy_from_slice(&b[..17]);
            return Err(IO);
        }
        self.bytes[start..start + b.len()].copy_from_slice(b);
        Ok(())
    }
    fn sync(&self) -> Result<()> {
        Ok(())
    }
}
fn image() -> Image {
    let mut img = Image {
        bytes: vec![0; 24 * 1024 * 1024],
        writes: 0,
        fail: 0,
    };
    prepare(&img, Edit::Create(2048, 32768, 7))
        .unwrap()
        .apply(&mut img)
        .unwrap();
    prepare(&img, Edit::Create(45056, 2048, 7))
        .unwrap()
        .apply(&mut img)
        .unwrap();
    img.bytes[45056 * 512..47104 * 512].fill(0xc3);
    img.writes = 0;
    img
}

#[test]
fn decoding_and_device_id() {
    let mut b = [0; 64 * 2];
    b[0..4].copy_from_slice(&[8, 1, 255, 1]);
    put64(&mut b, 16, 48000);
    b[24..27].copy_from_slice(b"USB");
    b[64..68].copy_from_slice(&[19, 1, 0, 1]);
    put64(&mut b, 72, 2048);
    put64(&mut b, 80, 17000);
    let list = decode(&b, 2, "/dev\tdevfs\t0\n/Volumes/test\texfat\t19\n").unwrap();
    assert_eq!(list[0].name(), "sdb");
    assert_eq!(list[0].label, "USB");
    assert_eq!(list[0].id, 8);
    assert_eq!(list[1].name(), "sdb1");
    assert_eq!(list[1].start, 2048);
    assert_eq!(list[1].sectors, 17000);
    assert_eq!(list[1].mount.as_deref(), Some("/Volumes/test"));
    assert!(list[1].removable);
    // Another stick of the same size is not the one that the user saw.
    assert_eq!(list[0].identity(), "8-1-255-0-48000-USB");
    b[24..32].copy_from_slice(b"A; -b \"c");
    let other = decode(&b, 1, "").unwrap();
    assert_eq!(other[0].identity(), "8-1-255-0-48000-A___b__c");
    assert!(decode(&b, 3, "").is_err());
    assert!(decode(&b, u32::MAX, "").is_err());
}

#[test]
fn boundaries() {
    let mut img = image();
    for change in [
        Edit::Create(0, 512, 7),
        Edit::Create(1024, 1025, 7),
        Edit::Create(47000, 2048, 7),
        Edit::Resize(0, 45056),
        Edit::Resize(0, 0),
        Edit::Create(u64::MAX, 2048, 7),
    ] {
        assert!(prepare(&img, change).is_err());
    }
    let pending = prepare(&img, Edit::Delete(1)).unwrap();
    img.bytes[12] = 1;
    assert!(pending.apply(&mut img).is_err());
    img.bytes[450] = 0xee;
    assert!(prepare(&img, Edit::Delete(0)).is_err());
    assert_eq!(img.writes, 0);
}

fn entry(name: &[u8], cluster: u32, length: u64, dir: bool, linear: bool) -> [u8; 96] {
    let mut b = [0; 96];
    b[0] = 0x85;
    b[1] = 2;
    b[4] = if dir { 0x10 } else { 0x20 };
    b[32] = 0xc0;
    b[33] = if linear { 3 } else { 1 };
    b[35] = name.len() as u8;
    put64(&mut b, 40, length);
    put32(&mut b, 52, cluster);
    put64(&mut b, 56, length);
    b[64] = 0xc1;
    let mut hash = 0u16;
    for (i, c) in name.iter().enumerate() {
        hash = hash
            .rotate_right(1)
            .wrapping_add(c.to_ascii_uppercase() as u16)
            .rotate_right(1);
        b[66 + 2 * i] = *c;
    }
    put16(&mut b, 36, hash);
    let mut checksum = 0u16;
    for c in b[..2].iter().chain(b[4..].iter()).copied() {
        checksum = checksum.rotate_right(1).wrapping_add(c as u16);
    }
    put16(&mut b, 2, checksum);
    b
}

/// Use upstream exfatprogs for an independent boot region, FAT and bitmap.
/// Inject a high directory, fragmented FAT chain and contiguous extent. No
/// host mounts or real block devices are used.
#[test]
#[ignore = "requires mkfs.exfat and fsck.exfat"]
fn exfat_resize_and_rollback() {
    let folder = std::env::temp_dir().join(format!("anyos-volumes-{}", std::process::id()));
    fs::create_dir(&folder).unwrap();
    let path = folder.join("private.img");
    let mut img = image();
    fs::File::create(&path)
        .unwrap()
        .set_len(32768 * 512)
        .unwrap();
    assert!(Command::new("mkfs.exfat")
        .args(["-c", "4096"])
        .arg(&path)
        .status()
        .unwrap()
        .success());
    let mut v = fs::read(&path).unwrap();
    let root = u32le(&v, 96);
    let heap = u32le(&v, 88) as usize * 512;
    let fat = u32le(&v, 80) as usize * 512;
    let count = u32le(&v, 92);
    let at = |cluster: u32| heap + (cluster as usize - 2) * 4096;
    let dir = count;
    let mut i = at(root);
    let mut map = 0;
    while v[i] != 0 {
        if v[i] == 0x81 {
            map = at(u32le(&v, i + 20));
        }
        i += 32;
    }
    assert!(map > 0);
    v[i..i + 96].copy_from_slice(&entry(b"Pictures", dir, 4096, true, false));
    let child = at(dir);
    v[child..child + 96].copy_from_slice(&entry(b"file.bin", dir - 2, 8192, false, true));
    v[child + 96..child + 192].copy_from_slice(&entry(b"second", 12, 8192, false, false));
    for (cluster, value) in [(dir - 2, 11), (dir - 1, 12), (12, 13), (dir - 3, 14)] {
        v[at(cluster)..at(cluster) + 4096].fill(value);
    }
    for cluster in [dir, dir - 2, dir - 1, 12, dir - 3] {
        let n = cluster as usize - 2;
        v[map + n / 8] |= 1 << (n % 8);
    }
    for (cluster, next) in [(dir, u32::MAX), (12, dir - 3), (dir - 3, u32::MAX)] {
        put32(&mut v, fat + cluster as usize * 4, next);
    }
    img.bytes[2048 * 512..(2048 + 32768) * 512].copy_from_slice(&v);
    let check = |img: &Image, n: usize| {
        let v = &img.bytes[2048 * 512..(2048 + n) * 512];
        fs::write(&path, v).unwrap();
        assert!(Command::new("fsck.exfat")
            .args(["-n"])
            .arg(&path)
            .status()
            .unwrap()
            .success());
        let addr = |c: u32| u32le(v, 88) as usize * 512 + (c as usize - 2) * 4096;
        let mut i = addr(u32le(v, 96));
        while v[i] != 0x85 {
            i += 32;
        }
        let sub = addr(u32le(v, i + 52));
        for (off, token) in [(0, 11), (96, 13)] {
            let first = u32le(v, sub + off + 52);
            let second = if v[sub + off + 33] & 2 != 0 {
                first + 1
            } else {
                u32le(v, fat + first as usize * 4)
            };
            assert_eq!(&v[addr(first)..addr(first) + 4096], &[token; 4096]);
            assert_eq!(&v[addr(second)..addr(second) + 4096], &[token + 1; 4096]);
        }
        assert_eq!(
            table::Table::load(img).unwrap().part(0).unwrap().sectors,
            n as u64
        );
        assert!(img.bytes[45056 * 512..47104 * 512]
            .iter()
            .all(|b| *b == 0xc3));
    };
    check(&img, 32768);
    let shrink = Edit::Resize(0, 16384);
    // Keep an otherwise valid exFAT volume behind OS, ESP or unknown
    // partition types. A signature must never override the table policy.
    for ty in [0x27, 0x82, 0x83, 0x8e, 0xbd, 0xcf, 0xef, 0xff] {
        img.bytes[450] = ty;
        assert!(prepare(&img, shrink).is_err());
    }
    img.bytes[450] = 7;
    img.bytes[446] = 0x80;
    assert!(prepare(&img, shrink).is_err());
    img.bytes[446] = 0;
    let slot = 2048 * 512 + i;
    for name in [b"Windows".as_slice(), b"eFi", b"boot", b"System"] {
        img.bytes[slot..slot + 96].copy_from_slice(&entry(name, dir, 4096, true, false));
        assert!(prepare(&img, shrink).is_err());
    }
    img.bytes[slot..slot + 96].copy_from_slice(&v[i..i + 96]);
    assert_eq!(img.writes, 0);
    for (off, mask) in [
        (106, 2),
        (12 * 512 + 23, 4),
        (map, 1),
        (child + 2, 1),
        (fat + 12 * 4, 1),
    ] {
        let address = 2048 * 512 + off;
        img.bytes[address] ^= mask;
        assert!(prepare(&img, shrink).is_err(), "bad metadata at {off}");
        img.bytes[address] ^= mask;
    }
    assert!(prepare(&img, Edit::Resize(0, 512)).is_err());
    assert_eq!(img.writes, 0);
    let initial = img.bytes.clone();
    let count = prepare(&img, shrink).unwrap().writes.len();
    for fail in 1..=count {
        img.writes = 0;
        img.fail = fail;
        assert!(prepare(&img, shrink).unwrap().apply(&mut img).is_err());
        assert_eq!(
            img.bytes.as_slice() == initial.as_slice(),
            true,
            "rollback {fail}"
        );
    }
    img.fail = 0;
    let plan = prepare(&img, shrink).unwrap();
    assert_eq!(plan.moved_bytes, 4 * 4096);
    plan.apply(&mut img).unwrap();
    check(&img, 16384);
    prepare(&img, Edit::Resize(0, 43008))
        .unwrap()
        .apply(&mut img)
        .unwrap();
    check(&img, 43008);
    fs::remove_file(path).unwrap();
    fs::remove_dir(folder).unwrap();
}

#[test]
fn size_checks() {
    assert_eq!(size("1m"), Ok(2048));
    assert_eq!(size("5G"), Ok(5 * 2048 * 1024));
    assert_eq!(size("1024"), Ok(1024));
    for bad in ["0", "-1K", "", "M", "12Mib", "18446744073709551615G"] {
        assert!(size(bad).is_err());
    }
}

fn gpt() -> Image {
    let mut img = Image {
        bytes: vec![0; 16384 * 512],
        writes: 0,
        fail: 0,
    };
    let d = &mut img.bytes;
    d[450] = 0xee;
    put32(d, 454, 1);
    put32(d, 458, 16383);
    d[510..512].copy_from_slice(&[0x55, 0xaa]);
    for (here, other, entries) in [(1, 16383, 2), (16383, 1, 16351)] {
        let h = &mut d[here * 512..(here + 1) * 512];
        h[..8].copy_from_slice(b"EFI PART");
        put32(h, 8, 0x10000);
        put32(h, 12, 92);
        put64(h, 24, here as u64);
        put64(h, 32, other);
        put64(h, 40, 34);
        put64(h, 48, 16350);
        h[56..72].fill(42);
        put64(h, 72, entries);
        put32(h, 80, 128);
        put32(h, 84, 128);
        put32(h, 88, table::crc(&[0; 128 * 128]));
        let sum = table::crc(&h[..92]);
        put32(h, 16, sum);
    }
    img
}

#[test]
fn gpt_mirrors_and_checksums() {
    let mut d = gpt();
    let mbr = d.bytes[..512].to_vec();
    prepare(&d, Edit::CreateGpt(2048, 8192, [9; 16]))
        .unwrap()
        .apply(&mut d)
        .unwrap();
    let read = || table::Table::load(&d).unwrap();
    assert!(read().is_gpt());
    assert_eq!(read().part(0).unwrap().sectors, 8192);
    assert!(prepare(&d, Edit::Boot(0)).is_err());
    assert!(prepare(&d, Edit::Kind(0, 7)).is_err());
    for candidate in [
        Edit::CreateGpt(10240, 2048, [9; 16]),
        Edit::CreateGpt(16350, 1, [0; 16]),
        Edit::CreateGpt(10240, 6144, [4; 16]),
        Edit::CreateGpt(2048, 1, [3; 16]),
    ] {
        assert!(prepare(&d, candidate).is_err());
    }
    for offset in [512 + 16, 1024, 16351 * 512, 16383 * 512 + 16] {
        d.bytes[offset] ^= 1;
        assert!(prepare(&d, Edit::Delete(0)).is_err());
        d.bytes[offset] ^= 1;
    }
    let initial = d.bytes.clone();
    for fail in 1..=4 {
        d.writes = 0;
        d.fail = fail;
        assert!(prepare(&d, Edit::Delete(0)).unwrap().apply(&mut d).is_err());
        assert_eq!(initial == d.bytes, true, "GPT rollback {fail}");
    }
    d.fail = 0;
    prepare(&d, Edit::Delete(0)).unwrap().apply(&mut d).unwrap();
    assert!(table::Table::load(&d).unwrap().parts.is_empty());
    assert_eq!(&d.bytes[..512], mbr.as_slice());
}

#[test]
fn setup_reinitializes_both_tables_and_rejects_stale_plans() {
    let mut disk = gpt();
    let plan = table::installer::initialize(&disk, None).unwrap();
    disk.bytes[450] = 7;
    assert!(plan.apply(&mut disk).is_err());
    assert_eq!(disk.writes, 0);
    table::installer::initialize(&disk, None).unwrap().apply(&mut disk).unwrap();
    let mbr = table::Table::load(&disk).unwrap();
    same_as_listed(&mbr, disk.sectors());
    assert!(!mbr.is_gpt() && mbr.parts.is_empty());
    assert!(disk.bytes[disk.bytes.len() - 33 * 512..].iter().all(|&b| b == 0));
    table::installer::initialize(&disk, Some([17; 16])).unwrap().apply(&mut disk).unwrap();
    let gpt = table::Table::load(&disk).unwrap();
    same_as_listed(&gpt, disk.sectors());
    assert!(gpt.is_gpt() && gpt.parts.is_empty());
}

#[test]
fn installer_media_and_its_partitions_are_busy() {
    let mut entries = [0; 128];
    entries[2] = 255;
    entries[5] = 1;
    entries[64] = 1;
    entries[69] = 1;
    let list = decode(&entries, 2, "/\tiso9660\t0").unwrap();
    assert!(list.iter().all(|d| d.mount.is_some()));
}

#[test]
fn unknown_volumes_are_neither_empty_nor_resized() {
    let empty = || Image { bytes: vec![0; 24 * 1024 * 1024], writes: 0, fail: 0 };
    assert!(table::Table::load(&empty()).is_ok());
    // ext4, a volume with its header at 4 KiB, LUKS2's second header,
    // ISO 9660, Btrfs and the last byte that is looked at.
    for (at, magic) in [
        (1080, &b"\x53\xef"[..]),
        (4096, b"\x01"),
        (16384, b"SKUL\xba\xbe"),
        (32769, b"CD001"),
        (65600, b"_BHRfS_M"),
        (1024 * 1024 - 1, b"\x01"),
    ] {
        let mut disk = empty();
        disk.bytes[at..at + magic.len()].copy_from_slice(magic);
        assert!(table::Table::load(&disk).is_err(), "{at}");
        assert!(prepare(&disk, Edit::Create(2048, 32768, 7)).is_err(), "{at}");
    }
    let mut disk = image();
    disk.bytes[450] = 0xcf;
    disk.bytes[2048 * 512..2057 * 512].fill(0x5a);
    let before = disk.bytes.clone();
    assert!(prepare(&disk, Edit::Resize(0, 32768)).is_err());
    assert!(disk.bytes == before && disk.writes == 0);
}

/// The list of the kernel leads to the same layout as the table itself.
fn same_as_listed(table: &table::Table, sectors: u64) {
    let layout = table.layout();
    let mut rows = Vec::new();
    for p in &layout.parts {
        let mut row = [0u8; 32];
        row[..4].copy_from_slice(&[p.index, p.kind, p.active as u8, layout.gpt as u8]);
        row[8..16].copy_from_slice(&p.start.to_le_bytes());
        row[16..24].copy_from_slice(&p.sectors.to_le_bytes());
        rows.extend(row);
    }
    let listed = table::Layout::listed(&rows, sectors, layout.gpt);
    assert_eq!(listed.as_ref(), Some(&layout));
    assert_eq!(listed.unwrap().gaps(), layout.gaps());
    if !rows.is_empty() {
        assert_eq!(table::Layout::listed(&rows, sectors, !layout.gpt), None);
        rows.extend(rows.clone());
        assert_eq!(table::Layout::listed(&rows, sectors, layout.gpt), None);
    }
}
