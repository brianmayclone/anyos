// SPDX-License-Identifier: MIT
mod common;
use common::{with, Disk, Heap, Random, Scarce};
use libregstore::{Answer, Entry, Error, Found, Hive, Memory, No, Store, Values};
use std::{cell::Cell, collections::BTreeMap, rc::Rc};

fn new(limit: usize) -> Hive<Heap> { Hive::create(Store::create(Heap, limit, 1 << 20).unwrap()) }
/// Repeats a call as the kernel does.
fn on<M: Memory, T>(h: &mut Hive<M>, disk: &Disk, mut f: impl FnMut(&mut Hive<M>) -> Answer<T>) -> core::result::Result<T, No> {
    loop {
        match f(h) {
            Err(Error::Missing(n)) => h.store.supply(n, &disk.page(n)).unwrap(),
            other => return other.unwrap(),
        }
    }
}
fn write<M: Memory>(h: &mut Hive<M>, disk: &mut Disk) {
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

/// A registry on a disk with 150 keys of 40 values each
fn sample() -> Disk {
    let (mut h, mut d) = (new(4000), Disk::default());
    for k in 0..150u32 {
        h.make(format!("KKey{k}").as_bytes(), 1).unwrap().unwrap();
        h.put(format!("KKey{k}\\S").as_bytes(), [b"list", b""], false, 1).unwrap().unwrap();
        for v in 0..40u32 {
            h.put(format!("KKey{k}\\VValue{v}").as_bytes(), [&k.to_le_bytes(), &[v as u8; 100]], false, 1).unwrap().unwrap();
        }
        write(&mut h, &mut d);
    }
    h.make(b"KEmpty", 1).unwrap().unwrap();
    h.put(b"KEmpty\\S", [b"list", b""], false, 1).unwrap().unwrap();
    write(&mut h, &mut d);
    d
}

/// The rest of the computer has taken all memory but this.
#[test]
fn little_memory_is_enough_to_read_and_for_small_changes() {
    let mut d = sample();
    for frames in [32, 40, 100] {
        let left = Rc::new(Cell::new(frames));
        let mut h = Hive::open(d.open_in(Scarce(left.clone()), 1024).unwrap()).unwrap();
        // Somebody else takes what is still free.
        left.set(0);
        let mut r = Random(frames as u64);
        for round in 0..600u32 {
            let (k, v) = (r.below(150), r.below(39));
            let path = format!("KKey{k}\\VValue{v}");
            let mut out = [0; 4];
            assert_eq!(on(&mut h, &d, |h| h.read(path.as_bytes(), 0, &mut out)), Ok(104));
            assert_eq!(out, (k as u32).to_le_bytes());
            let path = format!("KKey{k}\\VValue39");
            on(&mut h, &d, |h| h.put(path.as_bytes(), [&round.to_le_bytes(), b"new"], false, 2)).unwrap();
            // Reading goes on while the change waits.
            assert_eq!(on(&mut h, &d, |h| h.read(path.as_bytes(), 0, &mut out)), Ok(7));
            assert_eq!(out, round.to_le_bytes());
            let path = format!("KKey{}\\VValue0", r.below(150));
            assert_eq!(on(&mut h, &d, |h| h.read(path.as_bytes(), 0, &mut out)), Ok(104));
            write(&mut h, &mut d);
        }
        // A list that is longer than the memory
        let mut all = Values::default();
        on(&mut h, &d, |h| h.values_into(b"KKey7", &mut all)).unwrap();
        assert_eq!(all.entries.len(), 40);
        for k in 0..150 {
            let path = format!("KKey{k}\\VValue39");
            on(&mut h, &d, |h| h.put(path.as_bytes(), [&[k as u8; 4], &[39; 100]], false, 1)).unwrap();
            write(&mut h, &mut d);
        }
        for k in 0..150u32 {
            let path = format!("KKey{k}\\VValue39");
            on(&mut h, &d, |h| h.put(path.as_bytes(), [&k.to_le_bytes(), &[39; 100]], false, 1)).unwrap();
            write(&mut h, &mut d);
        }
    }
}

/// Memory goes back in the amount asked for, and nothing is lost with it.
#[test]
fn memory_goes_back() {
    let d = sample();
    let left = Rc::new(Cell::new(1000));
    let mut h = Hive::open(d.open_in(Scarce(left.clone()), 1024).unwrap()).unwrap();
    let read = |h: &mut Hive<Scarce>| for k in 0..150u32 {
        let mut out = [0; 4];
        assert_eq!(on(h, &d, |h| h.read(format!("KKey{k}\\VValue7").as_bytes(), 0, &mut out)), Ok(104));
        assert_eq!(out, k.to_le_bytes());
    };
    read(&mut h);
    assert!(h.store.pages() > 100);
    for most in [100, 50, 0] {
        h.store.shrink(most);
        assert_eq!(h.store.pages(), most.max(32));
        assert_eq!(left.get(), 1000 - h.store.pages());
    }
    on(&mut h, &d, |h| h.put(b"KEmpty\\VWaits", [b"here", b""], false, 2)).unwrap();
    h.store.shrink(0);
    let mut out = [0; 4];
    assert_eq!(on(&mut h, &d, |h| h.read(b"KEmpty\\VWaits", 0, &mut out)), Ok(4));
    assert_eq!(&out, b"here");
    read(&mut h);
}

/// Without memory for a change it does not happen at all.
#[test]
fn no_memory_leaves_no_half_change() {
    let d = sample();
    let left = Rc::new(Cell::new(32));
    let mut h = Hive::open(d.open_in(Scarce(left.clone()), 1024).unwrap()).unwrap();
    left.set(0);
    let mut done = 0;
    for k in 0..75 {
        // Each time to another place of the file
        let (from, to) = (format!("KKey{k}"), format!("KKey{}\\KMoved", 75 + k * 37 % 75));
        let result = loop {
            match h.rename(from.as_bytes(), to.as_bytes(), 9) {
                Err(Error::Missing(n)) => if let Err(e) = h.store.supply(n, &d.page(n)) { break Err(e) },
                other => break other,
            }
        };
        match result {
            Ok(answer) => { answer.unwrap(); done += 1 }
            Err(e) => assert_eq!(e, Error::Full),
        }
        let there = |h: &mut Hive<Scarce>, path: &str| on(h, &d, |h| h.find(path.as_bytes())).is_ok();
        assert_eq!(there(&mut h, &from), result.is_err());
        assert_eq!(there(&mut h, &to), result.is_ok());
    }
    assert!((1..75).contains(&done), "{done}");
}

/// Each change with an error at every page that it reads: all or nothing
#[test]
fn an_error_while_reading_changes_nothing() {
    let d = sample();
    type Step = fn(&mut Hive<Heap>) -> Answer<()>;
    let steps: [Step; 7] = [
        |h| h.make(b"KKey77\\KNew", 5),
        |h| h.put(b"KKey3\\VNew", [&[1; 900], b""], false, 5),
        |h| h.put(b"KKey99\\VValue5", [&[1; 9000], b""], false, 5),
        |h| h.remove(b"KKey50\\VValue7", 5),
        |h| h.remove(b"KEmpty", 5),
        |h| h.rename(b"KKey1", b"KKey149\\KDeep", 5),
        |h| h.rename(b"KKey1", b"KZ", 5),
    ];
    for (i, step) in steps.iter().enumerate() {
        for errors_at in 0.. {
            let mut h = Hive::open(d.open(1024).unwrap()).unwrap();
            let mut reads = 0;
            let done = loop {
                match step(&mut h) {
                    Err(Error::Missing(_)) if reads == errors_at => break false,
                    Err(Error::Missing(n)) => { reads += 1; h.store.supply(n, &d.page(n)).unwrap() }
                    other => { other.unwrap().unwrap(); break true }
                }
            };
            assert_eq!(h.store.changed(), done, "change {i} with an error at page {errors_at}");
            if done {
                assert!(errors_at > 2, "change {i} reads several pages");
                break;
            }
        }
    }
}

/// Also the largest keys can go when the file has no more room.
#[test]
fn a_full_registry_can_be_cleared() {
    let mut d = Disk::default();
    let mut h: Hive<Heap> = Hive::create(Store::create(Heap, 1024, 600).unwrap());
    h.make(b"KTop", 1).unwrap().unwrap();
    let mut n = 0u32;
    let full = |h: &mut Hive<Heap>, d: &Disk, path: &str, data: Option<&[u8]>| loop {
        let result = match data {
            Some(data) => h.put(path.as_bytes(), [data, b""], false, 2),
            None => h.make(path.as_bytes(), 2),
        };
        match result {
            Err(Error::Missing(n)) => h.store.supply(n, &d.page(n)).unwrap(),
            Err(e) => break Some(e),
            Ok(answer) => { answer.unwrap(); break None }
        }
    };
    loop {
        let key = format!("KTop\\KStep{n}");
        if let Some(e) = full(&mut h, &d, &key, None).or_else(|| full(&mut h, &d, &format!("{key}\\VData"), Some(&[7; 700]))) {
            assert_eq!(e, Error::Space);
            break;
        }
        n += 1;
        if n % 20 == 0 { write(&mut h, &mut d) }
    }
    assert!(n > 500, "{n}");
    write(&mut h, &mut d);
    // Not even a small change fits right after a commit.
    let mut more = 0;
    loop {
        write(&mut h, &mut d);
        let before = more;
        while full(&mut h, &d, &format!("KTop\\KStep{}\\VMore{more}", more * 31 % n), Some(&[5; 300])).is_none() { more += 1 }
        if more == before { break }
    }
    for i in 0..more {
        on(&mut h, &d, |h| h.remove(format!("KTop\\KStep{}\\VMore{i}", i * 31 % n).as_bytes(), 3)).unwrap();
        if i % 7 == 0 { write(&mut h, &mut d) }
    }
    let _ = on(&mut h, &d, |h| h.remove(format!("KTop\\KStep{n}").as_bytes(), 3));
    for i in (0..n).rev() {
        for path in [format!("KTop\\KStep{i}\\VData"), format!("KTop\\KStep{i}")] {
            on(&mut h, &d, |h| h.remove(path.as_bytes(), 3)).unwrap();
        }
        if i % 7 == 0 { write(&mut h, &mut d) }
    }
    assert!(names(&mut h, &d, b"KTop").is_empty());
}
