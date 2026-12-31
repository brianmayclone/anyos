//! Containers made here are read, and broken ones are refused.
use libole::{is_container, Container, Error};

const NOTHING: u32 = 0xFFFF_FFFF;
const END: u32 = 0xFFFF_FFFE;

struct Entry(&'static str, u8, [u32; 3], u32, u32);

fn put(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

/// Sectors: 0 table, 1 and 2 directory, 3 small table, 4 small stream, then "Big" in
/// reverse order, so that nobody can read it without the table.
fn sample(sector: usize) -> Vec<u8> {
    let big = pattern(9000);
    let pieces = big.len().div_ceil(sector);
    let mut out = vec![0u8; sector * (6 + pieces)];
    out[..8].copy_from_slice(b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1");
    let (major, shift) = if sector == 512 { (3, 9) } else { (4, 12) };
    out[26] = major;
    out[28..30].copy_from_slice(&[0xFE, 0xFF]);
    (out[30], out[32]) = (shift, 6);
    for (at, value) in [(44, 1), (48, 1), (56, 4096), (60, 3), (64, 1), (68, END)] {
        put(&mut out, at, value);
    }
    out[76..512].fill(0xFF);
    put(&mut out, 76, 0);

    let place = |n: usize| (n + 1) * sector;
    out[place(0)..place(1)].fill(0xFF);
    let first = 5 + pieces as u32 - 1;
    let mut table = vec![0xFFFF_FFFD, 2, END, END, END, END];
    table.extend((5..first).collect::<Vec<u32>>());
    for (n, value) in table.into_iter().enumerate() {
        put(&mut out, place(0) + 4 * n, value);
    }
    for (n, piece) in big.chunks(sector).enumerate() {
        let at = place(first as usize - n);
        out[at..at + piece.len()].copy_from_slice(piece);
    }
    let entries = [
        Entry("Root Entry", 5, [NOTHING, NOTHING, 2], 4, 256),
        Entry("Small", 2, [NOTHING, NOTHING, NOTHING], 2, 100),
        Entry("Big", 2, [1, 3, NOTHING], first, 9000),
        Entry("Folder", 1, [NOTHING, NOTHING, 4], 0, 0),
        Entry("\u{1}Olé", 2, [NOTHING, 5, NOTHING], 0, 64),
        Entry("empty", 2, [NOTHING, NOTHING, NOTHING], END, 0),
    ];
    for (n, Entry(name, kind, links, start, size)) in entries.into_iter().enumerate() {
        let at = place(1) + 128 * n;
        for (n, unit) in name.encode_utf16().enumerate() {
            out[at + 2 * n..][..2].copy_from_slice(&unit.to_le_bytes());
        }
        out[at + 64] = 2 * (name.encode_utf16().count() as u8 + 1);
        out[at + 66] = kind;
        for (n, link) in links.into_iter().enumerate() {
            put(&mut out, at + 68 + 4 * n, link);
        }
        put(&mut out, at + 116, start);
        put(&mut out, at + 120, size);
    }
    // "Small" is in small sectors 2 and 1, the other one in 0.
    for (n, value) in [END, END, 1].into_iter().enumerate() {
        put(&mut out, place(3) + 4 * n, value);
    }
    let small = pattern(100);
    let at = place(4);
    out[at..at + 64].fill(9);
    out[at + 128..at + 192].copy_from_slice(&small[..64]);
    out[at + 64..at + 100].copy_from_slice(&small[64..]);
    out
}

fn pattern(count: usize) -> Vec<u8> {
    (0..count).map(|n| (n * 7 + n / 251) as u8).collect()
}

#[test]
fn streams_are_found_and_read() {
    for sector in [512, 4096] {
        let bytes = sample(sector);
        assert!(is_container(&bytes));
        let c = Container::open(bytes).unwrap();
        let all: Vec<_> = c.streams().collect();
        assert_eq!(all, [("Big", 9000), ("Folder/\u{1}Olé", 64), ("Folder/empty", 0), ("Small", 100)]);
        assert_eq!(c.read("Big").unwrap(), pattern(9000));
        assert_eq!(c.read("SMALL").unwrap(), pattern(100));
        assert_eq!(c.read("folder/\u{1}OLÉ").unwrap(), [9; 64]);
        assert_eq!(c.read("Folder/empty").unwrap(), []);
        assert_eq!(c.read("Folder"), Err(Error::Missing));
    }
}

#[test]
fn circles_and_wrong_links_are_refused() {
    let open = |at, value| {
        let mut bytes = sample(512);
        put(&mut bytes, at, value);
        Container::open(bytes)
    };
    assert_eq!(Container::open(b"PK".to_vec()).err(), Some(Error::NotAContainer));
    // The directory follows itself, an entry is its own sibling, or a parent its child.
    assert_eq!(open(512 + 8, 1).err(), Some(Error::Damaged));
    assert_eq!(open(1024 + 128 + 68, 1).err(), Some(Error::Damaged));
    assert_eq!(open(1024 + 4 * 128 + 72, 3).err(), Some(Error::Damaged));
    // A list of tables that leads to itself
    assert_eq!(open(68, 5).err(), Some(Error::Damaged));
    // A stream larger than the file, and one that ends too early
    assert_eq!(open(1024 + 2 * 128 + 120, 1 << 30).err(), Some(Error::Damaged));
    assert_eq!(open(1024 + 2 * 128 + 120, 9900).unwrap().read("Big"), Err(Error::Damaged));
}

#[test]
fn broken_files_never_panic() {
    let read = |bytes: Vec<u8>| {
        if let Ok(c) = Container::open(bytes) {
            for (path, _) in c.streams() {
                let _ = c.read(path);
            }
        }
    };
    let whole = sample(512);
    for end in (0..whole.len()).step_by(3) {
        read(whole[..end].to_vec());
    }
    let mut state = 0x9E3779B97F4A7C15u64;
    let mut random = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 11) as usize
    };
    for _ in 0..100_000 {
        let mut bytes = whole.clone();
        for _ in 0..1 + random() % 5 {
            // Header, table and directory, where the numbers are
            let at = random() % 2560;
            bytes[at] = [0, 1, 2, 3, 5, 0xFF, 0xFE, 0x7F, random() as u8][random() % 9];
        }
        read(bytes);
    }
}
