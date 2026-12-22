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
