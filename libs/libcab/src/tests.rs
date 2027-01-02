// SPDX-License-Identifier: MIT
use super::*;
use std::{fs, path::Path, println, vec};

/// Archive with one stored folder
fn stored(name: &str, data: &[u8]) -> Vec<u8> {
    let mut b = vec![0; 36];
    b[..4].copy_from_slice(b"MSCF");
    let files = 44;
    let content = files + 16 + name.len() + 1;
    b[16..20].copy_from_slice(&(files as u32).to_le_bytes());
    (b[26], b[28]) = (1, 1);
    b.extend((content as u32).to_le_bytes());
    b.extend([1, 0, 0, 0]);
    b.extend((data.len() as u32).to_le_bytes());
    b.extend([0; 12]);
    b.extend(name.as_bytes());
    b.push(0);
    b.extend([0; 4]);
    b.extend((data.len() as u16).to_le_bytes());
    b.extend((data.len() as u16).to_le_bytes());
    b.extend(data);
    b
}
#[test]
fn reads_stored_files_and_refuses_bad_paths() {
    let cab = Cabinet::open(&stored("a\\b.sys", b"hello")).unwrap();
    assert_eq!(cab.files[0].name, "a/b.sys");
    assert_eq!(cab.data(&cab.files[0]), b"hello");
    for name in ["..\\x", "\\x", "c:\\x", "a\\\\b", "a\\..\\b"] {
        assert!(Cabinet::open(&stored(name, b"x")).is_none(), "{name}");
    }
    let good = stored("a", b"hello");
    for n in 0..good.len() {
        assert!(Cabinet::open(&good[..n]).is_none());
    }
}
/// The second block repeats bytes of the first one.
#[test]
fn unpacks_mszip_across_blocks() {
    let mut first = vec![b'C', b'K', 1, 0, 0x80, 0xff, 0x7f];
    let text: Vec<u8> = (0..32768u32).map(|i| (i * i >> 7) as u8).collect();
    first.extend(&text);
    // Fixed codes: length 3 at distance 1, end of the block
    let second = [b'C', b'K', 0x03, 0x02, 0x00];
    let mut b = stored("a.dll", b"");
    b.truncate(b.len() - 8);
    let size = text.len() as u32 + 3;
    (b[40], b[42]) = (2, 1);
    b[44..48].copy_from_slice(&size.to_le_bytes());
    for (data, len) in [(&first[..], 32768u16), (&second[..], 3)] {
        b.extend([0; 4]);
        b.extend((data.len() as u16).to_le_bytes());
        b.extend(len.to_le_bytes());
        b.extend(data);
    }
    let cab = Cabinet::open(&b).unwrap();
    let data = cab.data(&cab.files[0]);
    assert_eq!(data[..32768], text);
    assert_eq!(data[32768..], [text[32767]; 3]);
    for n in 0..80 {
        assert!(Cabinet::open(&b[..b.len() - 1 - n]).is_none());
    }
}
/// Vendor archives in the folder CAB_FILES, each beside a folder of the same
/// name with its contents
#[test]
fn unpacks_vendor_archives() {
    let Ok(root) = std::env::var("CAB_FILES") else { return };
    let (mut archives, mut files) = (0, 0);
    for entry in fs::read_dir(&root).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "cab") {
            continue;
        }
        let bytes = fs::read(&path).unwrap();
        let cab = Cabinet::open(&bytes).unwrap_or_else(|| panic!("{path:?}"));
        for f in &cab.files {
            let expected = fs::read(Path::new(&path.with_extension("")).join(&f.name)).unwrap();
            assert!(cab.data(f) == expected, "{path:?} {}", f.name);
            files += 1;
        }
        archives += 1;
        // Damage must not crash the decoder.
        let mut bad = bytes[..bytes.len().min(300_000)].to_vec();
        for i in (100..bad.len()).step_by(997) {
            bad[i] ^= 0x55;
        }
        Cabinet::open(&bad);
    }
    println!("{archives} archives, {files} files");
}

/// All files of an archive, unpacked piece by piece
fn pieces(b: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
    let mut all: Vec<(String, Vec<u8>)> = Vec::new();
    let mut read = |at: u64, to: &mut [u8]| {
        to.copy_from_slice(b.get(at as usize..at as usize + to.len())?);
        Some(())
    };
    stream::unpack(b.len() as u64, &mut read, &mut |f, data| {
        if data.is_empty() {
            all.push((f.name.clone(), Vec::new()));
        }
        all.last_mut()?.1.extend(data);
        Some(())
    })?;
    Some(all)
}
#[test]
fn pieces_are_the_same_files() {
    let good = stored("a\\b.sys", b"hello");
    assert_eq!(pieces(&good).unwrap(), [("a/b.sys".into(), b"hello".to_vec())]);
    for n in 0..good.len() {
        assert!(pieces(&good[..n]).is_none(), "{n}");
    }
    assert!(pieces(&stored("..\\x", b"x")).is_none());
    // A real archive, if one is named
    let Ok(path) = std::env::var("CAB") else { return };
    let b = fs::read(path).unwrap();
    let whole = Cabinet::open(&b).unwrap();
    let mut parts = pieces(&b).unwrap();
    assert_eq!(parts.len(), whole.files.len());
    for f in &whole.files {
        let at = parts.iter().position(|(name, _)| *name == f.name).unwrap();
        assert!(parts.swap_remove(at).1 == whole.data(f), "{}", f.name);
    }
}

#[test]
fn a_file_packed_alone() {
    let pack = |size: u32, body: &[u8]| {
        let mut b = b"SZDD\x88\xf0\x27\x33As".to_vec();
        b.extend(size.to_le_bytes());
        b.extend(body);
        b
    };
    let open = |b: &[u8]| crate::szdd::open(b, 1 << 20);
    // Three letters, then seven more that begin with the first: the copy reads what it writes.
    let b = pack(10, &[0b0111, b'a', b'b', b'c', 0xf0, 0xf4]);
    assert_eq!(open(&b).unwrap(), b"abcabcabca");
    // The window in front of the file is blank.
    assert_eq!(open(&pack(4, &[0b10, 0, 0, b'x'])).unwrap(), b"   x");
    // The size ends a copy.
    assert_eq!(open(&pack(5, &b[14..])).unwrap(), b"abcab");
    assert_eq!(open(&pack(0, &[])).unwrap(), b"");
    assert!(open(&b[..b.len() - 1]).is_none());
    assert!(open(&pack(11, &b[14..])).is_none());
    assert_eq!(crate::szdd::size(&b[..14]), open(&b).map(|f| f.len()));
    assert_eq!(crate::szdd::size(b"MSCF, not SZDD"), None);
    assert!(crate::szdd::open(&b, 9).is_none());
    assert!(open(b"SZDD").is_none() && open(b"MSCF\0\0\0\0\0\0\0\0\0\0\0").is_none());
}
