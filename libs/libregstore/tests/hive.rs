// SPDX-License-Identifier: MIT
mod common;
use common::{with, Disk, Heap, Random};
use libregstore::{Answer, Entry, Error, Found, Hive, No, Store};
use std::collections::BTreeMap;

fn new(limit: usize) -> Hive<Heap> { Hive::create(Store::create(Heap, limit, 1 << 20).unwrap()) }
/// Repeats a call as the kernel does.
fn on<T>(h: &mut Hive<Heap>, disk: &Disk, mut f: impl FnMut(&mut Hive<Heap>) -> Answer<T>) -> core::result::Result<T, No> {
    loop {
        match f(h) {
            Err(Error::Missing(n)) => h.store.supply(n, &disk.page(n)).unwrap(),
            other => return other.unwrap(),
        }
    }
}
fn write(h: &mut Hive<Heap>, disk: &mut Disk) {
    let Some(batch) = with(&mut h.store, &disk.clone(), &mut 0, |s| s.begin()).unwrap() else { return };
    batch.pages.iter().for_each(|n| disk.waiting.push((*n, *h.store.outgoing(*n).unwrap())));
    disk.flush();
    disk.waiting.push((batch.slot, *batch.head));
    disk.flush();
    h.store.finish(&batch);
}
/// Keys in steps of three, then values
fn all(h: &mut Hive<Heap>, disk: &Disk, path: &[u8]) -> core::result::Result<Vec<Entry>, No> {
    let mut entries: Vec<Entry> = Vec::new();
    loop {
        let after = entries.last().map_or(Vec::new(), |e| e.name.clone());
        let next = on(h, disk, |h| h.keys(path, &after, 3))?;
        entries.extend_from_slice(&next);
        if next.len() < 3 { break }
    }
    entries.extend(on(h, disk, |h| h.values(path))?);
    Ok(entries)
}
fn names(h: &mut Hive<Heap>, disk: &Disk, path: &[u8]) -> Vec<String> {
    all(h, disk, path).unwrap().into_iter().map(|e| String::from_utf8(e.name).unwrap()).collect()
}
fn number(h: &Hive<Heap>, path: &[u8]) -> (u64, u64) {
    // For keys in memory
    match h.find(path).unwrap().unwrap() { Found::Key { number, time } => (number, time), _ => panic!() }
}

#[test]
fn keys_and_values() {
    let (mut h, d) = (new(4000), Disk::default());
    assert_eq!(h.make(b"KA\\KB", 1).unwrap(), Err(No::Path));
    h.make(b"KSoft", 10).unwrap().unwrap();
    assert_eq!(h.make(b"KSOFT", 11).unwrap(), Err(No::Exists));
    h.make(b"KSOFT\\Kzz", 12).unwrap().unwrap();
    h.make(b"KSOFT\\KAa", 13).unwrap().unwrap();
    for (name, text) in [("VZeta", "one"), ("VAlpha", "two"), ("V", "three")] {
        h.put(&[b"KSOFT\\", name.as_bytes()].concat(), [b"\x01\0\0\0", text.as_bytes()], false, 14).unwrap().unwrap();
    }
    h.put(b"KSOFT\\S", [b"list", b""], false, 14).unwrap().unwrap();
    // Changing a value keeps its place and its spelling.
    h.put(b"Ksoft\\VZETA", [b"\x04\0\0\0", b"new!"], false, 15).unwrap().unwrap();
    assert_eq!(names(&mut h, &d, b"KSOFT"), ["KAa", "Kzz", "VZeta", "VAlpha", "V"]);
    let mut out = [0; 20];
    assert_eq!(h.read(b"KSOFT\\VZETA", 0, &mut out).unwrap(), Ok(8));
    assert_eq!(&out[..8], b"\x04\0\0\0new!");
    assert_eq!(h.read(b"KSOFT\\VZETA", 6, &mut out).unwrap(), Ok(8));
    assert_eq!(&out[..2], b"w!");
    assert_eq!(h.put(b"KSOFT\\VZETA", [b"", b""], true, 16).unwrap(), Err(No::Exists));
    assert_eq!(h.find(b"KSOFT\\VNONE").unwrap(), Err(No::Entry));
    assert_eq!(h.find(b"KNONE\\VNONE").unwrap(), Err(No::Path));
    for bad in [&b"XA"[..], b"KA/B", b"K\x80", b"KA\\", b"KSOFT\\K:", &[b'K'; 256]] {
        assert!(h.make(bad, 1).unwrap().is_err());
        assert!(h.find(bad).unwrap().is_err());
    }
    assert_eq!(h.remove(b"KSOFT", 20).unwrap(), Err(No::NotEmpty));
}

/// The time of a key is later than each change of its values, even if the
/// clock stands still or goes back.
#[test]
fn times_go_on() {
    let mut h = new(4000);
    h.make(b"KA", 100).unwrap().unwrap();
    let mut last = number(&h, b"KA").1;
    for (i, now) in [100, 100, 50, 300, 300].into_iter().enumerate() {
        h.put(b"KA\\VX", [&[i as u8], b""], false, now).unwrap().unwrap();
        let time = number(&h, b"KA").1;
        assert!(time > last && time >= now);
        last = time;
    }
    // The same again is no change.
    h.put(b"KA\\VX", [&[4], b""], false, 400).unwrap().unwrap();
    assert_eq!(number(&h, b"KA").1, last);
    h.remove(b"KA\\VX", 300).unwrap().unwrap();
    assert!(number(&h, b"KA").1 > last);
}

/// The number of a removed key is not used again, also not after a new start.
#[test]
fn numbers_are_never_used_again() {
    let (mut h, mut disk) = (new(4000), Disk::default());
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..50 {
        on(&mut h, &disk, |h| h.make(b"KA", 1)).unwrap();
        h.put(b"KA\\S", [b"list", b""], false, 1).unwrap().unwrap();
        assert!(seen.insert(number(&h, b"KA").0));
        on(&mut h, &disk, |h| h.remove(b"KA", 1)).unwrap();
        write(&mut h, &mut disk);
        h = Hive::open(disk.open(4000).unwrap()).unwrap();
        assert_eq!(on(&mut h, &disk, |h| h.find(b"KA")), Err(No::Entry));
        assert_eq!(on(&mut h, &disk, |h| h.find(b"KA\\S")), Err(No::Path), "the list is gone, too");
    }
}

#[test]
fn a_key_moves_with_everything_below() {
    let mut h = new(4000);
    for path in ["KA", "KA\\KB", "KA\\KB\\KC", "KD"] { h.make(path.as_bytes(), 1).unwrap().unwrap() }
    h.put(b"KA\\KB\\KC\\VX", [b"1", b"2"], false, 1).unwrap().unwrap();
    let before = number(&h, b"KA\\KB").0;
    assert_eq!(h.rename(b"KA\\KB", b"KA\\KB\\KC\\KE", 2).unwrap(), Err(No::Name), "not into itself");
    assert_eq!(h.rename(b"KA\\KB", b"KD", 2).unwrap(), Err(No::Exists));
    h.rename(b"KA\\KB", b"KD\\KNew", 2).unwrap().unwrap();
    assert_eq!(number(&h, b"KD\\KNEW").0, before);
    assert_eq!(h.find(b"KD\\KNEW\\KC\\VX").unwrap(), Ok(Found::Value { bytes: 2 }));
    assert_eq!(h.find(b"KA\\KB").unwrap(), Err(No::Entry));
    h.rename(b"KD\\KNEW", b"KD\\KNEW", 3).unwrap().unwrap();
    h.rename(b"KD\\KNEW", b"KD\\KnEw", 3).unwrap().unwrap();
    assert_eq!(names(&mut h, &Disk::default(), b"KD"), ["KnEw"]);
}

/// Random calls against a map of paths, with so little memory that pages go
/// and come back all the time
#[test]
fn like_a_map_of_paths() {
    for seed in 1..=8u64 {
        let mut r = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let (mut h, mut disk) = (new(480), Disk::default());
        let mut map: BTreeMap<String, Option<Vec<u8>>> = BTreeMap::new();
        let path = |r: &mut Random| {
            let mut p = String::new();
            for _ in 0..1 + r.below(4) { p += &format!("K{:A>1$}\\", r.below(5), 1 + 60 * r.below(3)) }
            p.trim_end_matches('\\').to_string()
        };
        let above = |p: &str| p.rsplit_once('\\').map(|(a, _)| a.to_string());
        for step in 0..3000 {
            if !h.room(70_000) || r.below(40) == 0 { write(&mut h, &mut disk) }
            assert!(h.room(70_000));
            let p = path(&mut r);
            let there = |map: &BTreeMap<_, _>, p: &str| above(p).map_or(true, |a| map.contains_key(&a));
            match r.below(10) {
                0..=3 => {
                    let expected = if !there(&map, &p) { Err(No::Path) } else if map.contains_key(&p) { Err(No::Exists) } else { Ok(()) };
                    assert_eq!(on(&mut h, &disk, |h| h.make(p.as_bytes(), step)), expected);
                    if expected.is_ok() { map.insert(p, None); }
                }
                4..=6 => {
                    let p = format!("{p}\\V{}", r.below(6));
                    let n = if r.below(15) == 0 { r.below(60_000) } else { r.below(100) };
                    let bytes = vec![r.next() as u8; n];
                    let expected = if there(&map, &p) { Ok(()) } else { Err(No::Path) };
                    assert_eq!(on(&mut h, &disk, |h| h.put(p.as_bytes(), [&bytes, b"end"], false, step)), expected);
                    if expected.is_ok() { map.insert(p, Some([&bytes[..], b"end"].concat())); }
                }
                7 => {
                    let p = map.range(p.clone()..).next().map_or(p, |(p, _)| p.clone());
                    let below = map.keys().any(|k| k.starts_with(&format!("{p}\\")));
                    let expected = if !there(&map, &p) { Err(No::Path) } else if !map.contains_key(&p) { Err(No::Entry) } else if below { Err(No::NotEmpty) } else { Ok(()) };
                    assert_eq!(on(&mut h, &disk, |h| h.remove(p.as_bytes(), step)), expected);
                    if expected.is_ok() { map.remove(&p); }
                }
                8 => {
                    let to = path(&mut r);
                    if on(&mut h, &disk, |h| h.rename(p.as_bytes(), to.as_bytes(), step)).is_ok() && p != to {
                        let old: Vec<String> = map.keys().filter(|k| **k == p || k.starts_with(&format!("{p}\\"))).cloned().collect();
                        assert!(!old.is_empty() && !map.contains_key(&to));
                        for k in old { let v = map.remove(&k).unwrap(); map.insert(format!("{to}{}", &k[p.len()..]), v); }
                    }
                }
                _ => {
                    let found = all(&mut h, &disk, p.as_bytes());
                    if !map.contains_key(&p) { assert_eq!(found, Err(No::Path)); continue }
                    let mut found: Vec<String> = found.unwrap().into_iter().map(|e| String::from_utf8(e.name).unwrap()).collect();
                    let first = format!("{p}\\");
                    let mut expected: Vec<String> = map.keys().filter_map(|k| k.strip_prefix(&first)).filter(|k| !k.contains('\\')).map(String::from).collect();
                    (found.sort(), expected.sort());
                    assert_eq!(found, expected);
                }
            }
        }
        write(&mut h, &mut disk);
        let mut h = Hive::open(disk.open(480).unwrap()).unwrap();
        for (p, v) in &map {
            let Some(v) = v else { on(&mut h, &disk, |h| h.find(p.as_bytes())).unwrap(); continue };
            let mut out = vec![0; v.len()];
            assert_eq!(on(&mut h, &disk, |h| h.read(p.as_bytes(), 0, &mut out)), Ok(v.len()));
            assert!(out == *v);
        }
    }
}

/// The longest value fits into the memory of a user, and so do several of
/// them one after the other.
#[test]
fn longest_values() {
    let (mut h, mut disk) = (new(1024), Disk::default());
    h.make(b"KA", 1).unwrap().unwrap();
    let bytes = vec![7u8; 1 << 20];
    for i in 0..20u8 {
        while !h.room(bytes.len()) { write(&mut h, &mut disk) }
        let name = [b"KA\\V".as_slice(), &[b'A' + i; 250]].concat();
        on(&mut h, &disk, |h| h.put(&name, [&[1, 0, 0, i], &bytes], false, 1)).unwrap();
    }
    let mut out = vec![0; 5];
    for i in 0..20u8 {
        let name = [b"KA\\V".as_slice(), &[b'A' + i; 250]].concat();
        assert_eq!(on(&mut h, &disk, |h| h.read(&name, 3, &mut out)), Ok(bytes.len() + 4));
        assert_eq!(out, [i, 7, 7, 7, 7]);
    }
}
