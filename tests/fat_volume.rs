//! Reads volumes that other programs made, and damaged ones. Writes, and lets
//! `fsck.fat` judge the result.
//!
//!     rustc --edition 2021 -O --test tests/fat_volume.rs -o /tmp/fat_volume && /tmp/fat_volume
//!
//! The volumes come from `mkfs.fat` and from QEMU, which presents a folder of
//! the host as a FAT disk.
#![allow(dead_code)]
extern crate alloc;

mod fs {
    pub mod vfs {
        #[derive(Debug, PartialEq, Clone, Copy)]
        pub enum FsError { 
            NotFound, NotADirectory, IsADirectory, NoSpace, IoError, NotSupported, InvalidPath,
            AlreadyExists, DirectoryNotEmpty, PermissionDenied, ReadOnly,
        }
    }
}
mod drivers {
    pub mod rtc {
        pub struct Time { pub year: u16, pub month: u8, pub day: u8, pub hours: u8, pub minutes: u8, pub seconds: u8 }
        pub fn recent_time() -> Time { Time { year: 2026, month: 1, day: 1, hours: 0, minutes: 0, seconds: 0 } }
    }
}
#[path = "../kernel/src/fs/fat"]
mod fat {
    pub mod bpb;
    pub mod datetime;
    pub mod lfn;
    pub mod volume;
}
use fat::volume::{Kind, Medium, Volume};
use fs::vfs::FsError;
use std::{cell::{Cell, RefCell}, collections::BTreeMap, path::PathBuf, process::Command, rc::Rc, sync::atomic::{AtomicUsize, Ordering}};

struct Disk { bytes: Rc<RefCell<Vec<u8>>>, start: usize, reads: Rc<Cell<usize>>, writes: Rc<Cell<usize>> }

impl Disk {
    fn new(bytes: Vec<u8>, start: usize) -> Self {
        Self { bytes: Rc::new(RefCell::new(bytes)), start, reads: Rc::default(), writes: Rc::new(Cell::new(usize::MAX)) }
    }
}

impl Medium for Disk {
    fn read(&self, sector: u32, buf: &mut [u8]) -> bool {
        assert!(!buf.is_empty() && buf.len() % 512 == 0);
        self.reads.set(self.reads.get() + 1);
        let at = self.start + sector as usize * 512;
        let all = self.bytes.borrow();
        let Some(bytes) = all.get(at..at + buf.len()) else { return false };
        buf.copy_from_slice(bytes);
        true
    }
    /// `writes` more of them succeed.
    fn write(&self, sector: u32, buf: &[u8]) -> bool {
        assert!(!buf.is_empty() && buf.len() % 512 == 0);
        let Some(left) = self.writes.get().checked_sub(1) else { return false };
        self.writes.set(left);
        let at = self.start + sector as usize * 512;
        let mut all = self.bytes.borrow_mut();
        let Some(bytes) = all.get_mut(at..at + buf.len()) else { return false };
        bytes.copy_from_slice(buf);
        true
    }
}

fn open(bytes: Vec<u8>, start: usize) -> Result<Volume<Disk>, FsError> {
    let sectors = (bytes.len() - start) as u64 / 512;
    Volume::open(Disk::new(bytes, start), sectors)
}

fn folder(name: &str) -> PathBuf {
    static NUMBER: AtomicUsize = AtomicUsize::new(0);
    let number = NUMBER.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("fat-volume-{}-{number}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn run(program: &str, args: &[&str]) {
    let out = Command::new(program).args(args).output().unwrap_or_else(|e| panic!("{program}: {e}"));
    assert!(out.status.success(), "{program}: {}", String::from_utf8_lossy(&out.stderr));
}

fn pattern(length: usize, seed: u32) -> Vec<u8> {
    let mut x = seed;
    (0..length).map(|_| { x = x.wrapping_mul(1664525).wrapping_add(1013904223); (x >> 24) as u8 }).collect()
}

/// A folder with ordinary content as a FAT disk
fn disk(bits: u32) -> (Vec<u8>, usize, Vec<(String, Vec<u8>)>) {
    let root = folder(&format!("tree{bits}"));
    let mut files = vec![
        ("README.TXT".to_string(), b"hello".to_vec()),
        ("Ein langer Name mit Leerzeichen.txt".into(), pattern(70_001, 1)),
        ("leer.dat".into(), vec![]),
        ("Fotos/Urlaub 2026/IMG_0001.jpeg".into(), pattern(3_000_000, 2)),
        ("Fotos/Urlaub 2026/exact.bin".into(), pattern(65536, 3)),
    ];
    for i in 0..300 { files.push((format!("viele/Datei Nummer {i}.txt"), pattern(i, i as u32))); }
    for (name, bytes) in &files {
        let path = root.join("in").join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    let image = root.join("disk.img");
    run("qemu-img", &["convert", "-O", "raw", &format!("fat:{bits}:{}", root.join("in").display()), image.to_str().unwrap()]);
    let bytes = std::fs::read(&image).unwrap();
    std::fs::remove_dir_all(&root).unwrap();
    let start = u32::from_le_bytes(bytes[454..458].try_into().unwrap()) as usize * 512;
    (bytes, start, files)
}

fn check(bits: u32, kind: Kind) {
    let (bytes, start, files) = disk(bits);
    let mut volume = open(bytes, start).unwrap();
    assert_eq!(volume.kind, kind);
    for (name, content) in &files {
        let node = volume.find(name).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert_eq!((node.size as usize, node.directory), (content.len(), false), "{name}");
        assert!(node.modified > 1_700_000_000);
        assert!(volume.content(&node).unwrap() == *content, "{name}");
        // Any part, also across clusters and the end
        for (offset, length) in [(0, 1), (1, 511), (511, 2), (4095, 40_000), (content.len().saturating_sub(3), 100), (content.len() + 5, 10)] {
            let mut part = vec![0xaa; length];
            let n = volume.read(node.cluster, node.size, offset as u64, &mut part).unwrap();
            let expected = content.get(offset..).map_or(&[][..], |rest| &rest[..length.min(rest.len())]);
            assert!(part[..n] == *expected, "{name} {offset} {length}");
        }
    }
    assert_eq!(volume.find("fotos/URLAUB 2026/img_0001.JPEG").unwrap().size, 3_000_000);
    assert_eq!(volume.find("viele").unwrap().directory, true);
    let many = volume.find("/viele/").unwrap().cluster;
    let mut names: Vec<_> = volume.folder(many).unwrap().iter().map(|e| e.name.clone()).collect();
    names.sort();
    assert_eq!(names.len(), 300);
    assert_eq!(names[0], "Datei Nummer 0.txt");
    assert_eq!(volume.find("fehlt").err(), Some(FsError::NotFound));
    assert_eq!(volume.find("README.TXT/x").err(), Some(FsError::NotADirectory));
}

#[test]
fn fat16_disk_of_qemu() { check(16, Kind::Fat16); }


fn formatted(bits: &str, sectors: usize, cluster: &str) -> Vec<u8> {
    let root = folder(&format!("mkfs{bits}-{sectors}-{cluster}"));
    let image = root.join("disk.img");
    std::fs::File::create(&image).unwrap().set_len(sectors as u64 * 512).unwrap();
    run("/usr/sbin/mkfs.fat", &["-F", bits, "-s", cluster, "-n", "STICK", image.to_str().unwrap()]);
    let bytes = std::fs::read(&image).unwrap();
    std::fs::remove_dir_all(&root).unwrap();
    bytes
}

/// Offsets of the table, the main folder and the first cluster
fn layout(b: &[u8]) -> (usize, usize, usize) {
    let u16_at = |at: usize| u16::from_le_bytes([b[at], b[at + 1]]) as usize;
    let u32_at = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize;
    let fat = if u16_at(22) != 0 { u16_at(22) } else { u32_at(36) };
    let main = u16_at(14) + b[16] as usize * fat;
    (u16_at(14) * 512, main * 512, (main + u16_at(17) / 16) * 512)
}

fn short(name: &[u8; 11], attributes: u8, cluster: u32, size: u32) -> [u8; 32] {
    let mut entry = [0; 32];
    entry[..11].copy_from_slice(name);
    entry[11] = attributes;
    entry[20..22].copy_from_slice(&((cluster >> 16) as u16).to_le_bytes());
    entry[26..28].copy_from_slice(&(cluster as u16).to_le_bytes());
    entry[28..].copy_from_slice(&size.to_le_bytes());
    entry
}

#[test]
fn empty_volumes_of_mkfs() {
    for (bits, sectors, cluster, kind) in [
        ("12", 2880, "1", Kind::Fat12), ("16", 65536, "4", Kind::Fat16), ("32", 1 << 20, "8", Kind::Fat32),
    ] {
        let mut volume = open(formatted(bits, sectors, cluster), 0).unwrap();
        assert_eq!(volume.kind, kind);
        // The label is no file.
        assert_eq!(volume.folder(0).unwrap().len(), 0, "{bits}");
        let (size, free) = volume.space();
        assert!(size > sectors as u64 * 500 - 70_000 && size <= sectors as u64 * 512, "{bits} {size}");
        assert!(free <= size && size - free <= 4096, "{bits} {size} {free}");
        assert!(volume.find("/").unwrap().directory);
    }
}

#[test]
fn twelve_bit_chains_cross_sectors() {
    let mut b = formatted("12", 2880, "1");
    let (fat, main, data) = layout(&b);
    // Every second cluster from 2 on, so that each step reads the table
    let chain: Vec<usize> = (0..1000).map(|i| 2 + i * 2).collect();
    let content = pattern(512 * chain.len() - 7, 9);
    for (i, &c) in chain.iter().enumerate() {
        let value = chain.get(i + 1).copied().unwrap_or(0xfff);
        let at = fat + c * 3 / 2;
        b[at] = value as u8;
        b[at + 1] = b[at + 1] & 0xf0 | (value >> 8) as u8;
        let part = &content[i * 512..content.len().min(i * 512 + 512)];
        b[data + (c - 2) * 512..][..part.len()].copy_from_slice(part);
    }
    b[main..main + 32].copy_from_slice(&short(b"\x9aBER    TXT", 0x20, 2, content.len() as u32));
    let mut volume = open(b, 0).unwrap();
    let node = volume.find("über.txt").unwrap();
    assert!(volume.content(&node).unwrap() == content);
}

#[test]
fn long_names_and_high_clusters_of_fat32() {
    let mut b = formatted("32", 1 << 20, "1");
    let (fat, _, data) = layout(&b);
    let set = |b: &mut Vec<u8>, cluster: usize, value: u32| b[fat + cluster * 4..][..4].copy_from_slice(&value.to_le_bytes());
    // The upper four bits of an entry mean nothing.
    let first = 70_000;
    set(&mut b, first, 0xf000_0000 | 80_000);
    set(&mut b, 80_000, 80_001);
    set(&mut b, 80_001, 0x0fff_ffff);
    let content = pattern(1500, 4);
    for (i, c) in [first, 80_000, 80_001].into_iter().enumerate() {
        let part = &content[i * 512..content.len().min(i * 512 + 512)];
        b[data + (c - 2) * 512..][..part.len()].copy_from_slice(part);
    }
    // The main folder goes on in a second cluster, in the middle of a name.
    set(&mut b, 2, 90_000);
    set(&mut b, 90_000, 0x0fff_ffff);
    let name = "Grüße 😀 aus dem Süden.txt";
    let entry = short(b"GRE~1   TXT", 0x20, first as u32, 1500);
    let mut units: Vec<u16> = name.encode_utf16().collect();
    units.push(0);
    while units.len() % 13 != 0 { units.push(0xffff); }
    let pieces = units.len() / 13;
    let mut records = vec![[0xe5u8; 32]; 15];
    for n in (1..=pieces).rev() {
        let mut e = [0u8; 32];
        e[0] = n as u8 | if n == pieces { 0x40 } else { 0 };
        e[11] = 0x0f;
        e[13] = fat::lfn::lfn_checksum(&entry[..11]);
        for (i, at) in [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30].into_iter().enumerate() {
            e[at..at + 2].copy_from_slice(&units[(n - 1) * 13 + i].to_le_bytes());
        }
        records.push(e);
    }
    records.push(entry);
    for (i, record) in records.iter().enumerate() {
        let at = if i < 16 { data + i * 32 } else { data + (90_000 - 2) * 512 + (i - 16) * 32 };
        b[at..at + 32].copy_from_slice(record);
    }
    let mut volume = open(b, 0).unwrap();
    assert_eq!(volume.folder(0).unwrap()[0].name, name);
    for path in [name, "grüSSe 😀 AUS dem süden.TXT", "GRE~1.TXT"] {
        let found = volume.find(path);
        if path.contains("SS") { assert_eq!(found.err(), Some(FsError::NotFound)); continue; }
        assert!(volume.content(&found.unwrap()).unwrap() == content);
    }
    assert!(volume.find("GRÜßE 😀 AUS DEM SÜDEN.TXT").is_ok());
}

#[test]
fn damaged_volumes_end_with_an_error() {
    let clean = formatted("16", 65536, "4");
    let (fat, main, data) = layout(&clean);
    let set = |b: &mut Vec<u8>, cluster: usize, value: u16| b[fat + cluster * 2..][..2].copy_from_slice(&value.to_le_bytes());
    // A folder that never ends, a file in a circle, clusters outside, a file
    // larger than its chain, and a folder that is its own parent
    let mut b = clean.clone();
    for (i, entry) in [
        short(b"CIRCLE     ", 0x10, 2, 0), short(b"LOOP    BIN", 0x20, 3, u32::MAX), short(b"OUTSIDE BIN", 0x20, 0xfff0, 5000),
        short(b"SHORT   BIN", 0x20, 4, 1 << 20), short(b"MAIN       ", 0x10, 0, 0), short(b"NOTHING BIN", 0x20, 0, 4000),
        short(b"ONE     BIN", 0x20, 1, 4000), short(b"A/B     BIN", 0x20, 5, 10),
    ].iter().enumerate() {
        b[main + i * 32..][..32].copy_from_slice(entry);
    }
    b[data..data + 2048].chunks_exact_mut(32).for_each(|e| e.copy_from_slice(&short(b"X          ", 0x20, 0, 0)));
    set(&mut b, 2, 2);
    set(&mut b, 3, 3);
    set(&mut b, 4, 0xffff);
    let mut volume = open(b, 0).unwrap();
    let circle = volume.find("CIRCLE").unwrap();
    assert_eq!(volume.folder(circle.cluster).err(), Some(FsError::IoError));
    for name in ["LOOP.BIN", "OUTSIDE.BIN", "SHORT.BIN", "NOTHING.BIN", "ONE.BIN"] {
        let node = volume.find(name).unwrap();
        assert_eq!(volume.content(&node).err(), Some(FsError::IoError), "{name}");
        assert!(volume.read(node.cluster, node.size, node.size as u64 - 1, &mut [0; 1]).is_err(), "{name}");
    }
    assert_eq!(volume.find("MAIN").err(), Some(FsError::NotFound));
    assert_eq!(volume.folder(0).unwrap().len(), 6);
}

#[test]
fn random_damage_never_panics() {
    let mut x = 7u64;
    let mut random = move |n: usize| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; x as usize % n };
    for (bits, sectors, cluster) in [("12", 2880, "1"), ("16", 20480, "1"), ("32", 70000, "1")] {
        let clean = formatted(bits, sectors, cluster);
        let (fat, main, data) = layout(&clean);
        for _ in 0..400 {
            let mut b = clean.clone();
            for _ in 0..random(6) { let at = random(90) + 3; b[at] = random(256) as u8; }
            for _ in 0..200 { b[fat + random(4096)] = random(256) as u8; }
            let folder = if bits == "32" { data } else { main };
            for i in 0..random(2000) { b[folder + i] = random(256) as u8; }
            for i in 0..8 { if random(2) == 0 { b[folder + i * 32 + 11] = [0x0f, 0x10, 0x20][random(3)]; b[folder + i * 32] = 0x41; } }
            let Ok(mut volume) = open(b, 0) else { continue };
            let Ok(main) = volume.folder(0) else { continue };
            for entry in main.iter().take(40) {
                assert!(!entry.name.contains('/') && !entry.name.is_empty());
                if entry.node.directory { let _ = volume.folder(entry.node.cluster); }
                let mut part = [0; 3000];
                let _ = volume.read(entry.node.cluster, entry.node.size, random(1 << 20) as u64, &mut part);
            }
        }
    }
}

#[test]
fn other_file_systems_are_refused() {
    let mut exfat = vec![0; 1 << 20];
    exfat[3..11].copy_from_slice(b"EXFAT   ");
    exfat[510..512].copy_from_slice(&[0x55, 0xaa]);
    let mut ntfs = exfat.clone();
    ntfs[3..11].copy_from_slice(b"NTFS    ");
    ntfs[11..14].copy_from_slice(&[0, 2, 8]);
    let mut larger = formatted("16", 65536, "4");
    larger.truncate(65535 * 512);
    for bytes in [exfat, ntfs, larger, vec![0; 1 << 20]] {
        assert_eq!(open(bytes, 0).err(), Some(FsError::NotSupported));
    }
}

/// Reading a large file from front to back looks each cluster up once.
#[test]
fn long_files_are_not_walked_again() {
    let (bytes, start, _) = disk(16);
    let reads = Rc::new(Cell::new(0));
    let sectors = (bytes.len() - start) as u64 / 512;
    let mut volume = Volume::open(Disk { reads: reads.clone(), ..Disk::new(bytes, start) }, sectors).unwrap();
    let node = volume.find("Fotos/Urlaub 2026/IMG_0001.jpeg").unwrap();
    reads.set(0);
    let mut part = [0; 65536];
    for offset in (0..3_000_000u64).step_by(65536) { volume.read(node.cluster, node.size, offset, &mut part).unwrap(); }
    assert!(reads.get() < 120, "{}", reads.get());
}

/// What `fsck.fat` finds. It changes nothing.
fn fsck(bytes: &[u8]) -> (bool, String) {
    let root = folder("fsck");
    let image = root.join("disk.img");
    std::fs::write(&image, bytes).unwrap();
    let out = Command::new("/usr/sbin/fsck.fat").args(["-n", "-v", image.to_str().unwrap()]).output().unwrap();
    std::fs::remove_dir_all(&root).unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr))
}

fn writable(bits: &str, sectors: usize, cluster: &str) -> (Volume<Disk>, Rc<RefCell<Vec<u8>>>, Rc<Cell<usize>>) {
    let disk = Disk::new(formatted(bits, sectors, cluster), 0);
    let (bytes, writes) = (disk.bytes.clone(), disk.writes.clone());
    (Volume::open(disk, sectors as u64).unwrap(), bytes, writes)
}

const SIZES: [(&str, usize, &str); 4] = [("12", 2880, "1"), ("16", 20480, "1"), ("32", 70000, "1"), ("32", 1 << 19, "4")];

fn all(volume: &mut Volume<Disk>, at: &str, found: &mut BTreeMap<String, Option<Vec<u8>>>) {
    let folder = volume.find(at).unwrap();
    let entries = volume.folder(folder.cluster).unwrap();
    for entry in entries.iter().filter(|e| !e.name.starts_with('.')) {
        let path = format!("{at}/{}", entry.name);
        if entry.node.directory {
            found.insert(path.clone(), None);
            all(volume, &path, found);
        } else {
            let content = volume.content(&entry.node).unwrap();
            found.insert(path, Some(content));
        }
    }
}

#[test]
fn written_files_are_what_other_programs_expect() {
    for (bits, sectors, cluster) in SIZES {
        let (mut v, bytes, _) = writable(bits, sectors, cluster);
        let (_, free) = v.space();
        v.create("Ordner", true).unwrap();
        v.create("Ordner/Über uns 😀.txt", false).unwrap();
        let content = pattern(100_000, 5);
        for (i, part) in content.chunks(777).enumerate() { v.write("ordner/über uns 😀.TXT", i as u64 * 777, part).unwrap(); }
        v.write("Ordner/über uns 😀.txt", 200_000, b"Ende").unwrap();
        let node = v.find("Ordner/Über uns 😀.txt").unwrap();
        let mut expected = content.clone();
        expected.resize(200_000, 0);
        expected.extend_from_slice(b"Ende");
        assert!(v.content(&node).unwrap() == expected);
        assert!(v.find("ORDNER/_BERUN~1.TXT").is_ok());
        assert_eq!(v.create("ORDNER", true).err(), Some(FsError::AlreadyExists));
        assert_eq!(v.remove("Ordner").err(), Some(FsError::DirectoryNotEmpty));
        assert_eq!(v.write("Ordner", 0, b"x").err(), Some(FsError::IsADirectory));
        for bad in ["a:b", "a?", "ende.", "ende ", "a\\b", &"n".repeat(256)] {
            assert_eq!(v.create(bad, false).err(), Some(FsError::InvalidPath), "{bad}");
        }
        v.create(&"n".repeat(255), false).unwrap();
        // Everybody recognizes a volume that is still in use.
        assert!(fsck(&bytes.borrow()).1.contains("Dirty bit is set") || bits == "12");
        v.close().unwrap();
        let (good, text) = fsck(&bytes.borrow());
        assert!(good, "{bits}: {text}");
        v.resize("Ordner/Über uns 😀.txt", 1000).unwrap();
        let node = v.find("Ordner/Über uns 😀.txt").unwrap();
        assert!(v.content(&node).unwrap() == content[..1000]);
        v.remove("Ordner/Über uns 😀.txt").unwrap();
        v.remove("Ordner").unwrap();
        v.remove(&"n".repeat(255)).unwrap();
        // The main folder may have grown on FAT32.
        assert!(free - v.space().1 <= 4096, "{bits}");
        v.close().unwrap();
        let (good, text) = fsck(&bytes.borrow());
        assert!(good, "{bits}: {text}");
    }
}

/// The same random changes on a volume and in memory
#[test]
fn random_changes_agree() {
    let mut x = 99u64;
    let mut random = move |n: usize| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; x as usize % n };
    for round in 0..24 {
        let (bits, sectors, cluster) = SIZES[round % 3];
        let (mut v, bytes, _) = writable(bits, sectors, cluster);
        let mut model: BTreeMap<String, Option<Vec<u8>>> = BTreeMap::new();
        for step in 0..500 {
            let folders: Vec<String> = std::iter::once(String::new())
                .chain(model.iter().filter(|(_, c)| c.is_none()).map(|(p, _)| p.clone())).collect();
            let paths: Vec<String> = model.keys().cloned().collect();
            let place = folders[random(folders.len())].clone();
            let name = match random(4) {
                0 => format!("{place}/F{}.BIN", random(30)),
                1 => format!("{place}/langer Name mit Nummer {}.dat", random(30)),
                2 => format!("{place}/Ähnlich {}", "ü".repeat(1 + random(60))),
                _ => format!("{place}/{}.x", random(1000)),
            };
            let some = if paths.is_empty() { name.clone() } else { paths[random(paths.len())].clone() };
            match random(8) {
                0 if place.matches('/').count() < 5 => {
                    let result = v.create(&name, true);
                    assert_eq!(result.is_ok(), !model.contains_key(&name), "{step} {name} {result:?}");
                    model.entry(name).or_insert(None);
                }
                1 | 2 => {
                    let result = v.create(&name, false);
                    assert_eq!(result.is_ok(), !model.contains_key(&name), "{step} {name} {result:?}");
                    model.entry(name).or_insert(Some(vec![]));
                }
                3 | 4 => {
                    let offset = random(9000);
                    let data = pattern(random(6000), step);
                    let result = v.write(&some, offset as u64, &data);
                    let Some(Some(content)) = model.get_mut(&some) else { assert!(result.is_err()); continue };
                    result.unwrap();
                    if !data.is_empty() {
                        content.resize(content.len().max(offset + data.len()), 0);
                        content[offset..offset + data.len()].copy_from_slice(&data);
                    }
                }
                5 => {
                    let size = random(12000);
                    let result = v.resize(&some, size as u64);
                    if let Some(Some(content)) = model.get_mut(&some) { result.unwrap(); content.resize(size, 0); } else { assert!(result.is_err()); }
                }
                6 => {
                    let full = paths.iter().any(|p| p.starts_with(&format!("{some}/")));
                    let result = v.remove(&some);
                    assert_eq!(result.is_ok(), model.contains_key(&some) && !full, "{step} {some} {result:?}");
                    if result.is_ok() { model.remove(&some); }
                }
                _ => {
                    let result = v.rename(&some, &name);
                    let fits = match (model.get(&some), model.get(&name)) {
                        (None, _) => false,
                        _ if some == name => true,
                        (Some(None), _) if name.starts_with(&format!("{some}/")) => false,
                        (_, None) | (Some(Some(_)), Some(Some(_))) => true,
                        _ => false,
                    };
                    assert_eq!(result.is_ok(), fits, "{step} {some} -> {name} {result:?}");
                    if fits && some != name {
                        for path in paths.iter().filter(|p| **p == some || p.starts_with(&format!("{some}/"))) {
                            let content = model.remove(path).unwrap();
                            model.insert(format!("{name}{}", &path[some.len()..]), content);
                        }
                    }
                }
            }
        }
        let mut found = BTreeMap::new();
        all(&mut v, "", &mut found);
        assert!(found == model, "round {round}");
        let free = v.space().1;
        v.close().unwrap();
        let (good, text) = fsck(&bytes.borrow());
        assert!(good, "round {round}: {text}");
        // Somebody else sees the same.
        let mut again = open(bytes.borrow().clone(), 0).unwrap();
        assert_eq!(again.space().1, free);
        let mut found = BTreeMap::new();
        all(&mut again, "", &mut found);
        assert!(found == model, "round {round}");
    }
}

#[test]
fn full_volumes_refuse_and_stay_whole() {
    for (bits, sectors, cluster) in &SIZES[..3] {
        let (mut v, bytes, _) = writable(bits, *sectors, cluster);
        v.create("gross", false).unwrap();
        let part = pattern(1 << 20, 1);
        let mut at = 0;
        while v.write("gross", at, &part).is_ok() { at += part.len() as u64; }
        assert_eq!(v.write("gross", at, &part).err(), Some(FsError::NoSpace));
        let left = v.space().1;
        assert!(left < 1 << 20);
        v.write("gross", at, &part[..left as usize]).unwrap();
        assert_eq!(v.create("Ordner", true).err(), Some(FsError::NoSpace));
        assert_eq!(v.resize("gross", u32::MAX as u64 + 1).err(), Some(FsError::NoSpace));
        let mut count = 0;
        while v.create(&format!("Datei mit langem Namen {count}"), false).is_ok() { count += 1; }
        v.resize("gross", 5).unwrap();
        v.create("Ordner", true).unwrap_or_else(|e| { assert_eq!((e, *bits), (FsError::NoSpace, if *bits == "32" { "" } else { bits })); v.find("").unwrap() });
        v.close().unwrap();
        let (good, text) = fsck(&bytes.borrow());
        assert!(good, "{bits}: {text}");
    }
}

/// Pulled out after any number of writes: the files that were there before are
/// complete, and nothing new shows foreign content.
#[test]
fn pulled_out_in_the_middle() {
    for (bits, sectors, cluster) in &SIZES[..3] {
        let (mut v, bytes, _) = writable(bits, *sectors, cluster);
        let kept = pattern(30_000, 8);
        v.create("bleibt.bin", false).unwrap();
        v.write("bleibt.bin", 0, &kept).unwrap();
        v.create("alt", true).unwrap();
        v.create("alt/weg.bin", false).unwrap();
        v.write("alt/weg.bin", 0, &kept[..9000]).unwrap();
        v.close().unwrap();
        let before = bytes.borrow().clone();
        for allowed in 0..80 {
            let disk = Disk::new(before.clone(), 0);
            let (bytes, writes) = (disk.bytes.clone(), disk.writes.clone());
            let mut v = Volume::open(disk, *sectors as u64).unwrap();
            writes.set(allowed);
            let mut steps = || -> Result<(), FsError> {
                v.create("Neuer Ordner", true)?;
                v.create("Neuer Ordner/neu.bin", false)?;
                for i in 0..5 { v.write("Neuer Ordner/neu.bin", i * 5000, &[7; 5000])?; }
                v.rename("alt/weg.bin", "Neuer Ordner/Anderer Name.bin")?;
                v.rename("alt", "Neuer Ordner/alt")?;
                v.resize("Neuer Ordner/neu.bin", 700)?;
                v.remove("Neuer Ordner/neu.bin")
            };
            if steps().is_err() {
                assert_eq!(v.create("mehr", false).err(), Some(FsError::ReadOnly));
            }
            let mut v = open(bytes.borrow().clone(), 0).unwrap();
            let mut found = BTreeMap::new();
            all(&mut v, "", &mut found);
            assert!(found["/bleibt.bin"].as_ref() == Some(&kept), "{bits} {allowed}");
            assert!(found.values().flatten().any(|c| *c == kept[..9000]), "{bits} {allowed}");
            if let Some(Some(new)) = found.get("/Neuer Ordner/neu.bin") { assert!(new.iter().all(|b| *b == 7), "{bits} {allowed}"); }
        }
    }
}

#[test]
fn small_steps_do_not_read_the_folder_again() {
    let disk = Disk::new(formatted("32", 1 << 19, "4"), 0);
    let reads = disk.reads.clone();
    let mut v = Volume::open(disk, 1 << 19).unwrap();
    for i in 0..1000 { v.create(&format!("Datei Nummer {i}.txt"), false).unwrap(); }
    v.write("Datei Nummer 500.txt", 0, &[1; 100]).unwrap();
    reads.set(0);
    for i in 0..1000 { v.write("Datei Nummer 500.txt", 100 + i * 4096, &[1; 4096]).unwrap(); }
    assert!(reads.get() < 4200, "{}", reads.get());
}

#[test]
fn random_damage_and_changes_never_panic() {
    let mut x = 21u64;
    let mut random = move |n: usize| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; x as usize % n };
    for (bits, sectors, cluster) in &SIZES[..3] {
        let clean = formatted(bits, *sectors, cluster);
        let (fat, main, data) = layout(&clean);
        for _ in 0..250 {
            let mut b = clean.clone();
            for _ in 0..random(4) { let at = random(90) + 3; b[at] = random(256) as u8; }
            for _ in 0..300 { b[fat + random(4096)] = random(256) as u8; }
            let folder = if *bits == "32" { data } else { main };
            for i in 0..random(2000) { b[folder + i] = random(256) as u8; }
            for i in 0..8 { if random(2) == 0 { b[folder + i * 32 + 11] = [0x0f, 0x10, 0x20][random(3)]; b[folder + i * 32] = 0x41; } }
            let Ok(mut v) = open(b, 0) else { continue };
            let Ok(entries) = v.folder(0) else { continue };
            let names: Vec<String> = entries.iter().take(20).map(|e| e.name.clone()).collect();
            drop(entries);
            for name in names {
                match random(6) {
                    0 => drop(v.write(&name, random(60_000) as u64, &[1; 3000])),
                    1 => drop(v.resize(&name, random(60_000) as u64)),
                    2 => drop(v.remove(&name)),
                    3 => drop(v.rename(&name, "anders")),
                    4 => drop(v.create(&format!("{name}/neu"), random(2) == 0)),
                    _ => drop(v.set_attributes(&name, 1)),
                }
            }
            let _ = v.close();
        }
    }
}
