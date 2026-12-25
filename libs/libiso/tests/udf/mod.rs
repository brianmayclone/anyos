//! UDF: an image with the rare cases made here, and images of genisoimage.
use super::*;

fn crc(data: &[u8]) -> u16 {
    let mut crc = 0u16;
    for byte in data {
        crc ^= (*byte as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 { crc << 1 ^ 0x1021 } else { crc << 1 };
        }
    }
    crc
}

fn put(data: &mut [u8], at: usize, bytes: &[u8]) {
    data[at..at + bytes.len()].copy_from_slice(bytes);
}

fn number(data: &mut [u8], at: usize, n: u32) {
    put(data, at, &n.to_le_bytes());
}

/// Fill in the head of a descriptor of this kind.
fn seal(data: &mut [u8], kind: u16, block: u32) {
    let len = data.len() - 16;
    let sum = crc(&data[16..]);
    put(data, 0, &kind.to_le_bytes());
    put(data, 2, &3u16.to_le_bytes());
    put(data, 8, &sum.to_le_bytes());
    put(data, 10, &(len as u16).to_le_bytes());
    number(data, 12, block);
    check(data);
}

fn check(data: &mut [u8]) {
    data[4] = 0;
    data[4] = data[..16].iter().fold(0, |sum: u8, b| sum.wrapping_add(*b));
}

/// Make the checksums right again, so that damage gets behind them.
fn repair(image: &mut [u8], places: &[usize]) {
    for at in places {
        let sector = &mut image[at / 2048 * 2048..][..2048];
        let kind = u16::from_le_bytes([sector[0], sector[1]]);
        if matches!(kind, 1..=9 | 256..=266) {
            let len = u16::from_le_bytes([sector[10], sector[11]]) as usize;
            if let Some(body) = sector.get(16..16 + len) {
                let sum = crc(body);
                put(sector, 8, &sum.to_le_bytes());
            }
            check(sector);
        }
    }
}

const START: u32 = 260;
const META: u32 = 8;
const META_BLOCKS: u32 = 24;
const BLOCKS: u32 = 400;

fn long(len: u32, block: u32, partition: u16) -> [u8; 16] {
    let mut data = [0; 16];
    number(&mut data, 0, len);
    number(&mut data, 4, block);
    put(&mut data, 8, &partition.to_le_bytes());
    data
}

fn short(len: u32, block: u32) -> [u8; 8] {
    let mut data = [0; 8];
    number(&mut data, 0, len);
    number(&mut data, 4, block);
    data
}

fn name(text: &str) -> Vec<u8> {
    if text.chars().all(|c| (c as u32) < 256) {
        [8].into_iter().chain(text.chars().map(|c| c as u8)).collect()
    } else {
        [16].into_iter().chain(text.encode_utf16().flat_map(u16::to_be_bytes)).collect()
    }
}

/// An entry of a folder. The file is in the metadata partition.
fn entry(text: &str, flags: u8, block: u32) -> Vec<u8> {
    let name = if text.is_empty() { Vec::new() } else { name(text) };
    let mut data = vec![0; (38 + name.len()).next_multiple_of(4)];
    data[16] = 1;
    data[18] = flags;
    data[19] = name.len() as u8;
    put(&mut data, 20, &long(2048, block, 1));
    put(&mut data, 38, &name);
    seal(&mut data, 257, 0);
    data
}

/// `addresses`: 0 short, 1 long, 3 the content itself.
fn file(kind: u8, size: u64, addresses: u16, list: &[u8], block: u32) -> Vec<u8> {
    let mut data = vec![0; 216 + list.len()];
    put(&mut data, 20, &4u16.to_le_bytes());
    put(&mut data, 24, &1u16.to_le_bytes());
    data[27] = kind;
    put(&mut data, 34, &addresses.to_le_bytes());
    number(&mut data, 44, 0x7FFF);
    put(&mut data, 48, &1u16.to_le_bytes());
    put(&mut data, 56, &size.to_le_bytes());
    put(&mut data, 64, &size.to_le_bytes());
    // Noon, two hours east of Greenwich.
    let mut date = [0; 12];
    put(&mut date, 0, &(1u16 << 12 | 120).to_le_bytes());
    put(&mut date, 2, &2026u16.to_le_bytes());
    put(&mut date, 4, &[12, 25, 12]);
    for at in [80, 92, 104, 116] {
        put(&mut data, at, &date);
    }
    number(&mut data, 128, 1);
    number(&mut data, 212, list.len() as u32);
    put(&mut data, 216, list);
    seal(&mut data, 266, block);
    data
}

/// Volume descriptors from sector 32, the partition from 260, the metadata
/// file from its block 8 on. Its second half lies in another place.
fn image() -> Vec<u8> {
    let mut image = vec![0; BLOCKS as usize * 2048];
    let mut set = |sector: u32, bytes: &[u8]| put(&mut image, sector as usize * 2048, bytes);
    for (n, id) in [b"BEA01", b"NSR03", b"TEA01"].into_iter().enumerate() {
        set(16 + n as u32, &[&[0], &id[..], &[1]].concat());
    }
    let mut anchor = vec![0; 512];
    put(&mut anchor, 16, &short(16 * 2048, 32));
    put(&mut anchor, 24, &short(16 * 2048, 64));
    seal(&mut anchor, 2, 256);
    set(256, &anchor);
    seal(&mut anchor, 2, BLOCKS - 1);
    set(BLOCKS - 1, &anchor);
    for list in [32, 64] {
        let mut first = vec![0; 512];
        put(&mut first, 24, b"\x08PROBE");
        first[24 + 31] = 6;
        put(&mut first, 56, &[1, 0, 1, 0, 2, 0, 3]);
        seal(&mut first, 1, list);
        set(list, &first);
        let mut partition = vec![0; 512];
        number(&mut partition, 16, 1);
        put(&mut partition, 20, &1u16.to_le_bytes());
        put(&mut partition, 24, b"\0+NSR03");
        number(&mut partition, 184, 1);
        number(&mut partition, 188, START);
        number(&mut partition, 192, BLOCKS - START - 1);
        seal(&mut partition, 5, list + 1);
        set(list + 1, &partition);
        let mut logical = vec![0; 440 + 70];
        number(&mut logical, 16, 2);
        put(&mut logical, 20, b"\0OSTA Compressed Unicode");
        let label = name("Größe");
        put(&mut logical, 84, &label);
        logical[84 + 127] = label.len() as u8;
        number(&mut logical, 212, 2048);
        put(&mut logical, 216, b"\0*OSTA UDF Compliant\0\0\0\0\x50\x02");
        put(&mut logical, 248, &long(2048, 0, 1));
        number(&mut logical, 264, 70);
        number(&mut logical, 268, 2);
        put(&mut logical, 440, &[1, 6, 1, 0, 0, 0]);
        put(&mut logical, 446, &[2, 64]);
        put(&mut logical, 450, b"\0*UDF Metadata Partition\x50\x02");
        put(&mut logical, 446 + 36, &1u16.to_le_bytes());
        for (at, n) in [(40, 0), (44, 1), (48, u32::MAX), (52, 32)] {
            number(&mut logical, 446 + at, n);
        }
        put(&mut logical, 446 + 56, &1u16.to_le_bytes());
        seal(&mut logical, 6, list + 2);
        set(list + 2, &logical);
        let mut end = vec![0; 512];
        seal(&mut end, 8, list + 3);
        set(list + 3, &end);
    }
    let half = META_BLOCKS / 2;
    let pieces = [short(half * 2048, META), short(half * 2048, META + 2 * half)].concat();
    for (at, kind) in [(0, 250), (1, 251)] {
        set(START + at, &file(kind, META_BLOCKS as u64 * 2048, 0, &pieces, at));
    }
    // Everything from here on is in the metadata partition.
    let mut set_meta = |block: u32, bytes: &[u8]| {
        for (n, piece) in bytes.chunks(2048).enumerate() {
            let block = block + n as u32;
            set(START + META + block + if block < half { 0 } else { half }, piece);
        }
    };
    let mut files = vec![0; 512];
    put(&mut files, 400, &long(2048, 1, 1));
    seal(&mut files, 256, 0);
    set_meta(0, &files);
    // Two sectors on both sides of the gap, entries cross their border.
    let mut top = [
        entry("", 10, 1),
        entry("inside.txt", 0, 2),
        entry("deleted", 4, 9),
        entry("Größe €.bin", 0, 3),
        entry("holes", 0, 4),
        entry("link", 0, 5),
        entry("sub", 2, 6),
        entry("again.txt", 0, 2),
    ].concat();
    for n in 0..55 {
        top.extend(entry(&format!("{n:02}{}", "x".repeat(n % 7)), 0, 2));
    }
    assert!((2049..=4096).contains(&top.len()), "{}", top.len());
    set_meta(1, &file(4, top.len() as u64, 0, &short(top.len() as u32, half - 1), 1));
    set_meta(half - 1, &top);
    set_meta(2, &file(5, 5, 3, b"Hallo", 2));
    // The list of pieces continues in block 7.
    let list = [long(4096, 100, 0), long(3 << 30 | 2048, 7, 1)].concat();
    set_meta(3, &file(5, 4096 + 3, 1, &list, 3));
    let mut more = vec![0; 24 + 16];
    number(&mut more, 20, 16);
    put(&mut more, 24, &long(3, 110, 0));
    seal(&mut more, 258, 7);
    set_meta(7, &more);
    let list = [long(2 << 30 | 4096, 0, 0), long(2048, 110, 0), long(1 << 30 | 2048, 100, 0)].concat();
    set_meta(4, &file(5, 8000, 1, &list, 4));
    let link = [&[5, 4, 0, 0][..], &name("sub"), &[3, 0, 0, 0, 5, 11, 0, 0], &name("inside.txt")].concat();
    set_meta(5, &file(12, link.len() as u64, 3, &link, 5));
    // This folder contains the top folder again.
    let sub = [entry("", 10, 1), entry("loop", 2, 1), entry("empty", 1, 8)].concat();
    set_meta(6, &file(4, sub.len() as u64, 3, &sub, 6));
    set_meta(8, &file(5, 0, 0, &[], 8));
    set(START + 100, &[1; 2048]);
    set(START + 101, &[2; 2048]);
    set(START + 110, b"Ende");
    image
}

#[test]
fn rare_cases_of_udf() {
    let image = image();
    if let Ok(path) = std::env::var("LIBISO_SAVE") {
        fs::write(path, &image).unwrap();
    }
    let index = open(&image).unwrap();
    assert_eq!(index.label, "Größe");
    let paths = paths(&index);
    assert_eq!(paths[..6], ["/inside.txt", "/Größe €.bin", "/holes", "/link", "/sub", "/again.txt"]);
    assert_eq!(paths.len(), 6 + 55 + 2);
    assert_eq!(paths[60..], ["/54xxxxx", "/sub/loop", "/sub/empty"]);
    for path in ["/inside.txt", "/link", "/again.txt", "/00", "/54xxxxx"] {
        assert_eq!(content(&image, &index, path), b"Hallo", "{path}");
    }
    assert_eq!(content(&image, &index, "/Größe €.bin"), [&[1; 2048][..], &[2; 2048], b"End"].concat());
    let holes = [&[0; 4096][..], b"Ende", &[0; 8000 - 4100]].concat();
    assert_eq!(content(&image, &index, "/holes"), holes);
    assert_eq!(content(&image, &index, "/sub/empty"), b"");
    assert_eq!(index.items[1].modified, 1_798_192_800);
}

#[test]
fn damaged_udf() {
    let good = image();
    // Without the first list the copy is used, and the same for the metadata.
    let mut bad = good.clone();
    bad[32 * 2048..48 * 2048].fill(0);
    bad[START as usize * 2048..][..2048].fill(0);
    assert_eq!(open(&bad).unwrap().items.len(), 63);
    bad[64 * 2048..80 * 2048].fill(0);
    assert_eq!(open(&bad).unwrap_err(), Error::Damaged);
    assert_eq!(open(&good[..270 * 2048]).unwrap_err(), Error::Damaged);
    // A list of pieces that continues in itself.
    let mut round = good.clone();
    let at = (START + META + 7) as usize * 2048;
    put(&mut round, at + 24, &long(3 << 30 | 2048, 7, 1));
    repair(&mut round, &[at]);
    assert_eq!(open(&round).unwrap_err(), Error::TooLarge);
    damage(&good, 60_000, repair);
    damage(&good, 10_000, |_, _| {});
}

fn compare(image: &[u8], index: &Index, source: &std::path::Path) -> usize {
    let mut count = 0;
    let mut open = vec![source.to_path_buf()];
    while let Some(folder) = open.pop() {
        for file in fs::read_dir(folder).unwrap().map(|file| file.unwrap()) {
            let kind = file.file_type().unwrap();
            if kind.is_dir() {
                open.push(file.path());
            } else if kind.is_file() {
                let path = format!("/{}", file.path().strip_prefix(source).unwrap().display());
                assert!(content(image, index, &path) == fs::read(file.path()).unwrap(), "{path}");
                count += 1;
            }
        }
    }
    count
}

/// With a short ISO 9660 part, as on the installation media of Windows.
#[test]
fn images_of_genisoimage() {
    let Some((_, source)) = made(&["-R"]) else { return };
    let out = source.with_file_name("udf.iso");
    let done = Command::new("genisoimage").args(["-quiet", "-udf", "-input-charset", "utf-8", "-V", "MADE", "-D", "-hide", "*", "-J", "-o"])
        .arg(&out).arg(&source).stderr(std::process::Stdio::null()).status();
    if !done.is_ok_and(|status| status.success()) {
        eprintln!("without genisoimage");
        return;
    }
    let image = fs::read(&out).unwrap();
    let index = open(&image).unwrap();
    assert_eq!(index.label, "MADE");
    assert_eq!(compare(&image, &index, &source), 203);
    damage(&image, 20_000, repair);
}
