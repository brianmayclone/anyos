//! A synthetic image, the decoders, and damaged variants of everything.
//!
//! `DMG_SAMPLES=FOLDER` adds local images, which are not in the repository.
use libdmg::codec::{adc, bzip2, lzfse, xz};
use libdmg::plist::{self, Value};
use libdmg::{udif, Error, Kind, Result, Source, Volume};
use std::{cell::RefCell, rc::Rc, time::Instant};

include!("packed.in");

fn sample() -> Vec<u8> {
    let mut v = b"anyOS reads disk images. ".repeat(40);
    v.extend(0..=255u8);
    v.extend([b'A'; 3000]);
    v
}

struct Random(u64);
impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

#[test]
fn decoders() {
    let text = sample();
    assert_eq!(bzip2::decode(BZIP2, text.len()).unwrap(), text);
    assert_eq!(bzip2::decode(&[BZIP2, BZIP2].concat(), 2 * text.len()).unwrap(), [text.clone(), text.clone()].concat());
    assert_eq!(xz(XZ, text.len()).unwrap(), text);
    assert!(bzip2::decode(BZIP2, text.len() - 1).is_err() && xz(XZ, text.len() - 1).is_err());
    // Three literals, a short and a long match.
    assert_eq!(adc::decode(&[0x82, 1, 2, 3, 0x00, 2, 0x40, 0, 0], 99).unwrap(), [1, 2, 3, 1, 2, 3, 3, 3, 3, 3]);
    // Literals with a match, the previous distance, end.
    let packed = [0xc8 - 0x08, 3, b'a', b'b', b'c', 0x46, b'x', 6, 0, 0, 0, 0, 0, 0, 0];
    assert_eq!(lzfse::lzvn(&packed, 99).unwrap(), b"abcabcxbcx");
    let mut stream = b"bvx-\x02\0\0\0hibvxn\x0a\0\0\0\x0f\0\0\0".to_vec();
    stream.extend(packed);
    stream.extend(b"bvx$");
    assert_eq!(lzfse::decode(&stream, 12).unwrap(), b"hiabcabcxbcx");
}

#[test]
fn damaged_streams_end() {
    let mut r = Random(7);
    for data in [BZIP2, XZ] {
        for _ in 0..3000 {
            let mut d = data.to_vec();
            for _ in 0..1 + r.below(3) {
                let at = r.below(d.len());
                d[at] = r.below(256) as u8;
            }
            let _ = (bzip2::decode(&d, 1 << 16), xz(&d, 1 << 16));
        }
    }
    for _ in 0..100_000 {
        let d: Vec<u8> = (0..1 + r.below(64)).map(|_| r.below(256) as u8).collect();
        assert!(lzfse::lzvn(&d, 4096).map_or(0, |v| v.len()) <= 4096);
        assert!(adc::decode(&d, 4096).map_or(0, |v| v.len()) <= 4096);
    }
}

#[test]
fn property_lists() {
    let xml = br#"<?xml version="1.0"?><!-- <a> --><plist version="1.0"><dict><key>N</key><string>A &amp; &#66;</string>
        <key>L</key><array><integer>-3</integer><true/><data> aGk= </data><dict/></array></dict></plist>"#;
    let v = plist::parse(xml).unwrap();
    assert_eq!(v.get("N").unwrap().text(), Some("A & B"));
    assert_eq!(v.get("L").unwrap().list()[..3], [Value::Integer(-3), Value::Bool(true), Value::Data(b"hi".to_vec())]);
    // {"a": "b", "n": 5}
    let mut b = b"bplist00\xd2\x01\x02\x03\x04\x51a\x51n\x51b\x10\x05".to_vec();
    b.extend([8, 13, 15, 17, 19, 0, 0, 0, 0, 0, 0, 1, 1]);
    b.extend([5u64, 0, 21].iter().flat_map(|n| n.to_be_bytes()));
    let v = plist::parse(&b).unwrap();
    assert_eq!((v.get("a").unwrap().text(), v.get("n")), (Some("b"), Some(&Value::Integer(5))));
    let mut r = Random(3);
    for data in [&xml[..], &b] {
        for _ in 0..20_000 {
            let mut d = data.to_vec();
            let at = r.below(d.len());
            d[at] = r.below(256) as u8;
            d.truncate(d.len() - r.below(2) * r.below(20));
            let _ = plist::parse(&d);
        }
    }
    assert!(plist::parse(&b"<array>".repeat(100_000)).is_err());
}

const BLOCK: usize = 4096;

fn put(d: &mut [u8], at: usize, bytes: &[u8]) {
    d[at..at + bytes.len()].copy_from_slice(bytes);
}

/// An HFS+ volume with a folder, a file, a link and a hard link.
fn hfs() -> Vec<u8> {
    let mut d = vec![0; 16 * BLOCK];
    let h = 1024;
    put(&mut d, h, b"H+\0\x04");
    put(&mut d, h + 40, &(BLOCK as u32).to_be_bytes());
    let fork = |size: u64, start: u32, blocks: u32| {
        let mut f = vec![0; 80];
        put(&mut f, 0, &size.to_be_bytes());
        put(&mut f, 12, &blocks.to_be_bytes());
        put(&mut f, 16, &start.to_be_bytes());
        put(&mut f, 20, &blocks.to_be_bytes());
        f
    };
    // Catalog: header and one leaf, in blocks 2 and 3.
    put(&mut d, h + 272, &fork(2 * BLOCK as u64, 2, 2));
    let head = 2 * BLOCK;
    d[head + 8] = 1;
    put(&mut d, head + 24, &1u32.to_be_bytes());
    put(&mut d, head + 32, &(BLOCK as u16).to_be_bytes());

    let record = |parent: u32, name: &str, id: u32, mode: u16, data: Option<(&[u8], u32)>| {
        let units: Vec<u8> = name.encode_utf16().flat_map(|u| u.to_be_bytes()).collect();
        let mut r = (6 + units.len() as u16).to_be_bytes().to_vec();
        r.extend(parent.to_be_bytes());
        r.extend((units.len() as u16 / 2).to_be_bytes());
        r.extend(units);
        let mut body = vec![0; if data.is_some() { 248 } else { 88 }];
        body[1] = if data.is_some() { 2 } else { 1 };
        put(&mut body, 8, &id.to_be_bytes());
        put(&mut body, 16, &(2_082_844_800u32 + 1_700_000_000).to_be_bytes());
        put(&mut body, 42, &mode.to_be_bytes());
        if let Some((bytes, block)) = data {
            put(&mut body, 88, &fork(bytes.len() as u64, block, bytes.len().div_ceil(BLOCK) as u32));
        }
        r.extend(body);
        r
    };
    let mut hard = record(16, "again", 21, 0o100644, Some((b"", 0)));
    let at = hard.len() - 248;
    put(&mut hard, at + 44, &7u32.to_be_bytes());
    put(&mut hard, at + 48, b"hlnkhfs+");
    let text = sample();
    let records = [
        record(1, "Test", 2, 0o40755, None),
        record(2, "\0\0\0\0HFS+ Private Data", 17, 0o40755, None),
        record(2, "A/B \u{e4}", 16, 0o40755, None),
        hard,
        record(16, "file", 18, 0o100755, Some((&text, 5))),
        record(16, "link", 19, 0o120755, Some((b"file", 4))),
        record(17, "iNode7", 20, 0o100600, Some((b"shared", 7))),
    ];
    put(&mut d, 5 * BLOCK, &text);
    put(&mut d, 4 * BLOCK, b"file");
    put(&mut d, 7 * BLOCK, b"shared");
    let leaf = 3 * BLOCK;
    d[leaf + 8] = 0xff;
    put(&mut d, leaf + 10, &(records.len() as u16).to_be_bytes());
    let mut at = 14;
    for (i, r) in records.iter().enumerate() {
        put(&mut d, leaf + at, r);
        put(&mut d, leaf + BLOCK - 2 * (i + 1), &(at as u16).to_be_bytes());
        at += r.len();
    }
    put(&mut d, leaf + BLOCK - 2 * (records.len() + 1), &(at as u16).to_be_bytes());
    d
}

fn base64(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    data.chunks(3)
        .map(|c| {
            let n = c.iter().fold(0, |n, &b| n << 8 | b as u32) << (8 * (3 - c.len()));
            (0..4).map(|i| if i <= c.len() { T[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' }).collect::<String>()
        })
        .collect()
}

/// Packs a disk with zlib. The last blocks are marked as unused.
fn dmg(disk: &[u8]) -> Vec<u8> {
    let (used, chunk) = (8 * BLOCK, 2 * BLOCK);
    let (mut file, mut runs) = (Vec::new(), Vec::new());
    let mut run = |method: u32, start: usize, len: usize, at: usize, packed: usize| {
        runs.extend(method.to_be_bytes());
        runs.extend([0; 4]);
        runs.extend([start / 512, len / 512, at, packed].iter().flat_map(|&n| (n as u64).to_be_bytes()));
    };
    for (i, part) in disk[..used].chunks(chunk).enumerate() {
        let packed = libzip::zlib::zlib_compress(part);
        run(0x8000_0005, i * chunk, chunk, file.len(), packed.len());
        file.extend(packed);
    }
    run(2, used, disk.len() - used, 0, 0);
    run(0xffff_ffff, disk.len(), 0, 0, 0);
    let mut table = vec![0; 204];
    put(&mut table, 0, b"mish\0\0\0\x01");
    put(&mut table, 16, &(disk.len() as u64 / 512).to_be_bytes());
    put(&mut table, 64, &2u32.to_be_bytes());
    put(&mut table, 72, &libzip::crc32::crc32(&disk[..used]).to_be_bytes());
    put(&mut table, 200, &(runs.len() as u32 / 40).to_be_bytes());
    table.extend(runs);
    let xml = format!(
        "<plist><dict><key>resource-fork</key><dict><key>blkx</key><array><dict><key>Data</key><data>{}</data></dict></array></dict></dict></plist>",
        base64(&table)
    );
    let mut koly = vec![0; 512];
    put(&mut koly, 0, b"koly\0\0\0\x04");
    put(&mut koly, 216, &(file.len() as u64).to_be_bytes());
    put(&mut koly, 224, &(xml.len() as u64).to_be_bytes());
    put(&mut koly, 492, &(disk.len() as u64 / 512).to_be_bytes());
    file.extend(xml.as_bytes());
    file.extend(koly);
    file
}

#[test]
fn synthetic_image() {
    let file = dmg(&hfs());
    let Ok(udif::Opened::Image(image)) = udif::Image::open(Box::new(file.clone())) else { panic!() };
    image.verify().unwrap();
    let v = libdmg::open(Box::new(file)).unwrap();
    assert_eq!(v.name, "Test");
    let paths: Vec<_> = (1..v.nodes.len()).map(|i| v.path(i)).collect();
    assert_eq!(paths, ["A:B \u{e4}", "A:B \u{e4}/again", "A:B \u{e4}/file", "A:B \u{e4}/link"]);
    let text = v.find("A:B \u{e4}/file").unwrap();
    let node = &v.nodes[text];
    assert_eq!((node.kind, node.mode, node.modified), (Kind::File, 0o755, 1_700_000_000));
    assert_eq!(v.content(text, 1 << 20).unwrap(), sample());
    let again = v.find("A:B \u{e4}/again").unwrap();
    assert_eq!((v.content(again, 99).unwrap(), v.nodes[again].mode), (b"shared".to_vec(), 0o600));
    let link = v.find("A:B \u{e4}/link").unwrap();
    assert_eq!((v.nodes[link].kind, v.content(link, 99).unwrap()), (Kind::Link, b"file".to_vec()));
    assert!(matches!(v.content(text, 10), Err(Error::Unsupported(_))));
}

fn use_volume(v: Volume) {
    let mut left = 1 << 20;
    for (i, n) in v.nodes.iter().enumerate() {
        let _ = v.path(i);
        if n.size < left {
            left -= n.size;
            let _ = v.content(i, 1 << 20);
        }
    }
}

#[test]
fn damaged_container() {
    let file = dmg(&hfs());
    let mut r = Random(11);
    for _ in 0..4000 {
        let mut f = file.clone();
        for _ in 0..1 + r.below(3) {
            let at = r.below(f.len());
            f[at] = [0, 0xff, r.below(256) as u8][r.below(3)];
        }
        if let Ok(v) = libdmg::open(Box::new(f)) {
            use_volume(v);
        }
    }
    for len in 0..file.len() {
        assert!(libdmg::open(Box::new(file[..len].to_vec())).is_err());
    }
}

/// A disk that notes what is read and returns changed bytes.
#[derive(Clone)]
struct Disk {
    data: Rc<dyn Source>,
    seen: Rc<RefCell<Vec<(u64, usize)>>>,
    changes: Vec<(u64, u8)>,
}

impl Source for Disk {
    fn len(&self) -> u64 {
        self.data.len()
    }
    fn read_at(&self, at: u64, buf: &mut [u8]) -> Result<()> {
        self.data.read_at(at, buf)?;
        if self.changes.is_empty() {
            self.seen.borrow_mut().push((at, buf.len()));
        }
        let mut hit = false;
        for &(c, value) in &self.changes {
            if c >= at && c < at + buf.len() as u64 {
                buf[(c - at) as usize] = value;
                hit = true;
            }
        }
        // Repair the checksum of APFS objects, or damage never gets past it.
        if hit && buf.len() == BLOCK {
            let sums = |start: (u64, u64), d: &[u8]| {
                d.chunks_exact(4).fold(start, |(a, b), w| {
                    let a = (a + u32::from_le_bytes(w.try_into().unwrap()) as u64) % 0xffff_ffff;
                    (a, (b + a) % 0xffff_ffff)
                })
            };
            let (a, b) = sums((0, 0), &buf[8..]);
            let first = 0xffff_ffff - (a + b) % 0xffff_ffff;
            let second = 0xffff_ffff - (a + first) % 0xffff_ffff;
            buf[..8].copy_from_slice(&(second << 32 | first).to_le_bytes());
        }
        Ok(())
    }
}

/// Damages the metadata of a volume for `seconds`.
fn damage(data: Rc<dyn Source>, seconds: u64, seed: u64) -> (usize, usize) {
    let disk = Disk { data, seen: Rc::default(), changes: Vec::new() };
    libdmg::open(Box::new(disk.clone())).unwrap();
    let seen = disk.seen.take();
    let (mut r, mut rounds, mut opened) = (Random(seed), 0, 0);
    let start = Instant::now();
    while start.elapsed().as_secs() < seconds {
        let changes = (0..1 + r.below(3))
            .map(|_| {
                let (at, len) = seen[r.below(seen.len())];
                (at + r.below(len) as u64, [0, 0xff, 1, r.below(256) as u8][r.below(4)])
            })
            .collect();
        if let Ok(v) = libdmg::open(Box::new(Disk { changes, ..disk.clone() })) {
            use_volume(v);
            opened += 1;
        }
        rounds += 1;
    }
    (rounds, opened)
}

#[test]
fn damaged_file_system() {
    let (rounds, opened) = damage(Rc::new(hfs()), 2, 5);
    assert!(rounds > 1000 && opened > 0);
}

#[test]
fn local_images() {
    let Some(folder) = std::env::var_os("DMG_SAMPLES") else { return };
    let files: Vec<_> = std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().path()).collect();
    let work = |path: &std::path::Path| {
        let file = std::fs::read(path).unwrap();
        let Ok(udif::Opened::Image(image)) = udif::Image::open(Box::new(file)) else { panic!("{path:?}") };
        image.verify().unwrap();
        // Unpacked once, so that each round only costs the metadata.
        let mut disk = vec![0; image.len() as usize];
        image.read_at(0, &mut disk).unwrap();
        let result = damage(Rc::new(disk), 20, 9);
        println!("{}: {result:?} rounds, opened", path.file_name().unwrap().to_string_lossy());
    };
    std::thread::scope(|s| files.iter().for_each(|f| drop(s.spawn(|| work(f)))));
}
