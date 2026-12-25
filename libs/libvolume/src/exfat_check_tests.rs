use super::exfat::{boot_checksum, set_checksum};
use super::exfat_check::{check, Report};
use super::*;
use std::{fs, os::unix::fs::FileExt, process::Command};

const FAT: usize = 24;
const HEAP: usize = 600;
const CLUSTERS: u32 = 60000;
const ROOT: u32 = 200;
const EOC: u32 = u32::MAX;

struct Volume(Vec<u8>);
impl Disk for Volume {
    fn sectors(&self) -> u64 {
        self.0.len() as u64 / 512
    }
    fn read(&self, lba: u64, data: &mut [u8]) -> Result<()> {
        let at = lba as usize * 512;
        data.copy_from_slice(&self.0[at..at + data.len()]);
        Ok(())
    }
    fn write(&mut self, _: u64, _: &[u8]) -> Result<()> {
        panic!("a check must not write")
    }
    fn sync(&self) -> Result<()> {
        Ok(())
    }
}

/// A volume with one sector per cluster. Directories soon need several.
impl Volume {
    fn new() -> Self {
        let mut v = Volume(vec![0; (HEAP + CLUSTERS as usize) * 512]);
        let b = &mut v.0;
        b[3..11].copy_from_slice(b"EXFAT   ");
        put64(b, 72, (HEAP + CLUSTERS as usize) as u64);
        for (at, n) in [(80, FAT as u32), (84, 500), (88, HEAP as u32), (92, CLUSTERS), (96, ROOT)] {
            put32(b, at, n);
        }
        b[108] = 9;
        b[110] = 1;
        b[510..512].copy_from_slice(&[0x55, 0xaa]);
        v.seal();
        // Bitmap in clusters 2 to 16, upcase table in 20.
        v.chain(&(2..17).collect::<Vec<_>>());
        v.chain(&[20]);
        v.chain(&[ROOT]);
        let mut root = vec![0; 64];
        root[0] = 0x81;
        put32(&mut root, 20, 2);
        put64(&mut root, 24, 7500);
        root[32] = 0x82;
        put32(&mut root, 52, 20);
        put64(&mut root, 56, 512);
        v.fill(ROOT, &root);
        v
    }
    fn seal(&mut self) {
        let sum = boot_checksum(&self.0[..12 * 512]);
        for at in (11 * 512..12 * 512).step_by(4) {
            put32(&mut self.0, at, sum);
        }
        self.0.copy_within(..12 * 512, 12 * 512);
    }
    fn at(cluster: u32) -> usize {
        (HEAP + cluster as usize - 2) * 512
    }
    fn fill(&mut self, cluster: u32, data: &[u8]) {
        self.0[Self::at(cluster)..][..data.len()].copy_from_slice(data);
    }
    fn link(&mut self, cluster: u32, next: u32) {
        put32(&mut self.0, FAT * 512 + cluster as usize * 4, next);
    }
    fn mark(&mut self, cluster: u32) {
        self.0[Self::at(2) + (cluster as usize - 2) / 8] |= 1 << ((cluster - 2) % 8);
    }
    fn chain(&mut self, clusters: &[u32]) {
        for (i, c) in clusters.iter().enumerate() {
            self.link(*c, clusters.get(i + 1).copied().unwrap_or(EOC));
            self.mark(*c);
        }
    }
    /// Behind the system entries of the root directory.
    fn add(&mut self, sets: &[Vec<u8>]) {
        self.fill_at(Self::at(ROOT) + 64, &sets.concat());
    }
    fn fill_at(&mut self, at: usize, data: &[u8]) {
        self.0[at..at + data.len()].copy_from_slice(data);
    }
    fn check(&self) -> Report {
        check(self).unwrap()
    }
    fn errors(&self) -> Vec<String> {
        self.check().errors.messages
    }
}

fn set(name: &str, first: u32, length: u64, dir: bool, linear: bool) -> Vec<u8> {
    let units: Vec<u16> = name.encode_utf16().collect();
    let names = units.len().div_ceil(15);
    let mut b = vec![0; 64 + names * 32];
    b[0] = 0x85;
    b[1] = 1 + names as u8;
    b[4] = if dir { 0x10 } else { 0x20 };
    b[32] = 0xc0;
    b[33] = if linear { 3 } else { 1 };
    b[35] = units.len() as u8;
    put64(&mut b, 40, length);
    put32(&mut b, 52, first);
    put64(&mut b, 56, length);
    for (i, part) in units.chunks(15).enumerate() {
        b[64 + i * 32] = 0xc1;
        for (k, unit) in part.iter().enumerate() {
            put16(&mut b, 66 + i * 32 + k * 2, *unit);
        }
    }
    seal(b)
}
fn seal(mut b: Vec<u8>) -> Vec<u8> {
    let sum = set_checksum(&b);
    put16(&mut b, 2, sum);
    b
}
fn has(messages: &[String], text: &str) -> bool {
    messages.iter().any(|m| m.contains(text))
}

#[test]
fn sound_volume() {
    let mut v = Volume::new();
    v.chain(&[300, 310, 305]);
    v.mark(400);
    v.mark(401);
    v.add(&[
        set("scattered", 300, 1300, false, false),
        set("contiguous", 400, 1024, false, true),
        set("empty", 0, 0, false, false),
    ]);
    let r = v.check();
    assert_eq!((&r.errors.messages, &r.warnings.messages), (&vec![], &vec![]));
    assert_eq!((r.directories, r.files, r.clusters), (1, 3, 15 + 1 + 1 + 3 + 2));
    assert!(!r.dirty);
}

/// Entries of one file on both sides of a cluster border, in a scattered
/// directory and in a contiguous one whose FAT entries are meaningless.
#[test]
fn entries_across_clusters() {
    for linear in [false, true] {
        let mut v = Volume::new();
        let clusters = if linear { [500, 501, 502] } else { [500, 520, 510] };
        v.chain(&clusters);
        if linear {
            v.link(500, 7);
            v.link(501, 0);
        }
        let mut data = Vec::new();
        let mut names = 0;
        while data.len() + 160 <= 3 * 512 {
            data.extend(set(&format!("a name with more than thirty units {names}"), 0, 0, false, false));
            names += 1;
        }
        assert!(data.len() > 1024 && 512 % 160 != 0);
        data.resize(3 * 512, 0);
        for (c, part) in clusters.iter().zip(data.chunks(512)) {
            v.fill(*c, part);
        }
        v.add(&[set("folder", 500, 1536, true, linear)]);
        let r = v.check();
        assert_eq!(r.errors.messages, Vec::<String>::new());
        assert_eq!((r.directories, r.files), (2, names));
    }
}

#[test]
fn shared_clusters_and_chains() {
    let mut v = Volume::new();
    v.chain(&[300, 301]);
    v.add(&[set("one", 300, 1024, false, false), set("two", 301, 512, false, true)]);
    assert_eq!(v.errors(), ["/two: uses a cluster that is already in use"]);

    // A loop ends, in a file as well as in a directory of unknown length.
    let mut v = Volume::new();
    v.chain(&[300, 301]);
    v.link(301, 300);
    v.add(&[set("loop", 300, 1 << 20, false, false)]);
    assert_eq!(v.errors(), ["/loop: uses a cluster that is already in use"]);
    let mut v = Volume::new();
    v.link(ROOT, ROOT);
    assert_eq!(v.errors(), ["/: uses a cluster that is already in use"]);
    // A directory that contains itself.
    let mut v = Volume::new();
    v.add(&[set("self", ROOT, 512, true, false)]);
    assert_eq!(v.errors(), ["/self: uses a cluster that is already in use"]);

    let mut v = Volume::new();
    v.chain(&[300, 301]);
    v.chain(&[310]);
    v.link(310, 0);
    v.chain(&[320]);
    v.link(320, 0xffff_fff7);
    v.chain(&[330, 331]);
    v.add(&[
        set("short", 300, 1500, false, false),
        set("free", 310, 1000, false, false),
        set("bad", 320, 1000, false, false),
    ]);
    let r = v.check();
    assert_eq!(r.errors.count, 3);
    assert!(has(&r.errors.messages, "/short: the cluster chain ends too early"));
    assert!(has(&r.errors.messages, "/free: the cluster chain leads to a free cluster"));
    assert!(has(&r.errors.messages, "/bad: the cluster chain leads to a bad cluster"));
    assert_eq!(r.lost, 2);

    let mut v = Volume::new();
    v.chain(&[300, 301]);
    v.add(&[
        set("long", 300, 512, false, false),
        set("outside", CLUSTERS + 2, 512, false, false),
        set("end", CLUSTERS + 1, 1024, false, true),
    ]);
    v.mark(CLUSTERS + 1);
    let r = v.check();
    assert_eq!(r.errors.count, 2);
    assert!(has(&r.warnings.messages, "/long: the cluster chain is longer"));
}

#[test]
fn damaged_entries() {
    let mut sum = set("sum", 0, 0, false, false);
    sum[70] ^= 1;
    let mut valid = set("valid", 300, 512, false, false);
    put64(&mut valid, 40, 513);
    let mut name = set("a name of more than fifteen units", 0, 0, false, false);
    name[35] = 60;
    let mut v = Volume::new();
    v.chain(&[300]);
    v.add(&[sum, seal(valid)]);
    let errors = v.errors();
    assert_eq!(errors.len(), 2);
    assert!(has(&errors, "wrong checksum") && has(&errors, "/valid: has more valid data"));
    let mut v = Volume::new();
    v.add(&[seal(name), set("behind", 0, 0, false, false)]);
    let r = v.check();
    assert_eq!((r.errors.count, r.files), (1, 1));

    // Fewer entries than announced: the next file is still found.
    let mut cut = set("cut", 0, 0, false, false);
    cut[1] = 4;
    let mut v = Volume::new();
    v.add(&[cut, set("behind", 0, 0, false, false)]);
    assert_eq!(v.check().files, 1);
    assert!(has(&v.errors(), "incomplete entry"));
    // An entry that leaves the directory.
    let mut v = Volume::new();
    let end = Volume::at(ROOT) + 512;
    for at in (Volume::at(ROOT) + 64..end).step_by(32) {
        v.0[at] = 0x05;
    }
    v.fill_at(end - 64, &set("last", 0, 0, false, false)[..64]);
    assert_eq!(v.errors(), ["/: has an incomplete entry"]);
}

/// Deleted entries and additions of other systems are no damage.
#[test]
fn additions() {
    let mut vendor = set("vendor", 0, 0, false, false);
    vendor.extend([0; 32]);
    vendor[1] = 3;
    vendor[96] = 0xe1;
    vendor[97] = 3;
    put32(&mut vendor, 116, 300);
    put64(&mut vendor, 120, 512);
    let mut deleted = set("deleted", 300, 512, false, false);
    for entry in deleted.chunks_mut(32) {
        entry[0] &= 0x7f;
    }
    let mut benign = vec![0; 32];
    benign[0] = 0xa0;
    let mut v = Volume::new();
    v.mark(300);
    v.add(&[deleted, benign, seal(vendor)]);
    let r = v.check();
    assert_eq!((r.errors.count, r.lost, r.files), (0, 0, 1));
}

#[test]
fn allocation_bitmap() {
    let mut v = Volume::new();
    v.chain(&[300]);
    v.mark(301);
    v.mark(CLUSTERS + 1);
    v.0[Volume::at(2) + 298 / 8] &= !(1 << (298 % 8));
    v.add(&[set("file", 300, 512, false, false)]);
    let r = v.check();
    assert_eq!(r.errors.messages, ["Allocation bitmap: 1 clusters in use are marked as free"]);
    assert_eq!(r.lost, 2);
    let mut v = Volume::new();
    put64(&mut v.0, Volume::at(ROOT) + 24, 7000);
    assert!(has(&v.errors(), "Allocation bitmap: has a wrong length"));
    let mut v = Volume::new();
    v.0[Volume::at(ROOT)] = 1;
    assert_eq!(v.errors(), ["/: has no allocation bitmap"]);
}

#[test]
fn boot_sector() {
    let mut v = Volume::new();
    v.0[106] = 2;
    v.0[112] = 80;
    let r = v.check();
    assert!(r.dirty && r.clean() && r.warnings.count == 0);
    v.0[200] = 1;
    assert_eq!(v.check().errors.count, 1);
    // Wrong geometry is reported and never followed.
    for (at, n) in [(72, u32::MAX), (80, 0), (84, 1), (88, 24), (92, u32::MAX), (92, CLUSTERS + 1), (96, 1), (96, CLUSTERS + 2)] {
        let mut v = Volume::new();
        put32(&mut v.0, at, n);
        v.seal();
        assert_eq!(v.check().errors.count, 1, "offset {at}");
    }
    let mut v = Volume::new();
    v.0[109] = 200;
    v.seal();
    assert_eq!(v.check().errors.count, 1);
    v.0[3] = 0;
    assert!(check(&v).is_err());
}

/// No damage makes the check fail or run without an end.
#[test]
fn random_damage() {
    let mut seed = 0x2313u64;
    let mut random = |n: usize| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as usize % n
    };
    for _ in 0..300 {
        let mut v = Volume::new();
        v.chain(&[300, 301, 302]);
        v.chain(&[310]);
        v.fill(310, &set("inner", 300, 1500, false, false));
        v.add(&[set("folder", 310, 512, true, false), set("file", 0, 0, false, false)]);
        for _ in 0..4 {
            let (from, size) = [(0, 512), (Volume::at(ROOT), 512), (Volume::at(310), 96), (FAT * 512, 1300)][random(4)];
            v.0[from + random(size)] = random(256) as u8;
        }
        let _ = check(&v);
    }
}

struct Image(fs::File, u64, u64);
impl Disk for Image {
    fn sectors(&self) -> u64 {
        self.2
    }
    fn read(&self, lba: u64, data: &mut [u8]) -> Result<()> {
        self.0.read_exact_at(data, (self.1 + lba) * 512).map_err(|_| "read")
    }
    fn write(&mut self, _: u64, _: &[u8]) -> Result<()> {
        panic!("a check must not write")
    }
    fn sync(&self) -> Result<()> {
        Ok(())
    }
}

/// A volume of another implementation.
#[test]
#[ignore = "requires mkfs.exfat"]
fn new_volume_of_exfatprogs() {
    let path = std::env::temp_dir().join(format!("anyos-check-{}.img", std::process::id()));
    fs::File::create(&path).unwrap().set_len(256 << 20).unwrap();
    let made = Command::new("mkfs.exfat").arg(&path).output().unwrap().status.success();
    let r = check(&Image(fs::File::open(&path).unwrap(), 0, (256 << 20) / 512));
    fs::remove_file(&path).unwrap();
    let r = r.unwrap();
    assert!(made);
    assert_eq!((&r.errors.messages, &r.warnings.messages), (&vec![], &vec![]));
}

/// EXFAT_CHECK=IMAGE:FIRST_SECTOR checks a partition of a disk image.
#[test]
#[ignore = "requires an image"]
fn image_from_environment() {
    let Ok(place) = std::env::var("EXFAT_CHECK") else { return };
    let (path, start) = place.rsplit_once(':').unwrap();
    let file = fs::File::open(path).unwrap();
    let start: u64 = start.parse().unwrap();
    let sectors = file.metadata().unwrap().len() / 512 - start;
    let r = check(&Image(file, start, sectors)).unwrap();
    std::println!(
        "directories {} files {} clusters {} of {} bytes, lost {}, dirty {}, errors {} {:#?} warnings {} {:#?}",
        r.directories, r.files, r.clusters, r.cluster_bytes, r.lost, r.dirty,
        r.errors.count, r.errors.messages, r.warnings.count, r.warnings.messages
    );
}
