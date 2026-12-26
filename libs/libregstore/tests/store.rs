// SPDX-License-Identifier: MIT
mod common;
use common::{with, Disk, Heap, Random};
use libregstore::{Error, Store, PAGE};
use std::collections::BTreeMap;

type Model = BTreeMap<Vec<u8>, Vec<u8>>;

fn key(r: &mut Random) -> Vec<u8> {
    let mut k = (r.below(40) as u64).to_be_bytes().to_vec();
    let long = if r.below(20) == 0 { 590 } else { 12 };
    k.extend((0..r.below(long)).map(|_| b'A' + r.below(3) as u8));
    k
}
fn value(r: &mut Random) -> Vec<u8> {
    let n = match r.below(40) { 0 => r.below(60_000), 1..=4 => r.below(1200), _ => r.below(90) };
    let seed = r.next() as u8;
    (0..n).map(|i| seed.wrapping_add(i as u8)).collect()
}
fn all(s: &mut Store<Heap>, disk: &Disk) -> Result<Model, Error> {
    let (mut out, mut from, mut n) = (Model::new(), Vec::new(), 0);
    while let Some((k, v)) = with(s, disk, &mut n, |s| {
        let Some((k, d)) = s.seek(&from)? else { return Ok(None) };
        let mut v = vec![0; d.len()];
        s.read(&d, 0, &mut v)?;
        Ok(Some((k.to_vec(), v)))
    })? {
        assert!(k >= from, "the order holds");
        from = k.clone();
        from.push(0);
        out.insert(k, v);
    }
    Ok(out)
}
fn change(s: &mut Store<Heap>, disk: &Disk, model: &mut Model, r: &mut Random) -> Result<(), Error> {
    let (k, mut n) = (key(r), 0);
    if r.below(3) == 0 {
        // Often one that is there
        let k = model.range(k.clone()..).next().map_or(k, |(k, _)| k.clone());
        let gone = with(s, disk, &mut n, |s| s.remove(&k))?;
        assert_eq!(gone, model.remove(&k).is_some());
    } else {
        let v = value(r);
        with(s, disk, &mut n, |s| s.put(&k, &v))?;
        model.insert(k, v);
    }
    Ok(())
}

/// Random changes against a simple map. The power fails at every write of
/// many commits; what is left must be the last or the next complete state.
#[test]
fn a_power_failure_leaves_a_complete_state() {
    for seed in 1..=24u64 {
        let mut r = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let limit = if seed % 2 == 0 { 400 } else { 4000 };
        let (mut disk, mut model, mut durable) = (Disk::default(), Model::new(), None::<Model>);
        let mut s = Store::create(Heap, limit, 1 << 20).unwrap();
        for _ in 0..60 {
            for _ in 0..r.below(60) {
                match change(&mut s, &disk, &mut model, &mut r) {
                    Ok(()) => {}
                    Err(Error::Full) => break,
                    Err(e) => panic!("{e:?}"),
                }
            }
            let next = model.clone();
            let Some(batch) = with(&mut s, &disk, &mut 0, |s| s.begin()).unwrap() else { continue };
            // Changes go on while the batch is on its way.
            for _ in 0..r.below(20) {
                if change(&mut s, &disk, &mut model, &mut r) == Err(Error::Full) { break }
            }
            let stop = r.below(batch.pages.len() + 3);
            let writes = |disk: &mut Disk, s: &Store<Heap>, until: usize| {
                for (i, n) in batch.pages.iter().enumerate() {
                    if i == until { return }
                    disk.waiting.push((*n, *s.outgoing(*n).unwrap()));
                }
                if until <= batch.pages.len() { return }
                disk.flush();
                disk.waiting.push((batch.slot, *batch.head));
            };
            let mut broken = disk.clone();
            writes(&mut broken, &s, stop);
            for _ in 0..3 {
                let left = broken.failed(&mut r);
                match (left.open(limit), &durable) {
                    (Ok(mut old), was) => {
                        let found = all(&mut old, &left).expect("no damage");
                        assert!(found == next || Some(&found) == was.as_ref(), "seed {seed}: a mixed state");
                        // It can be changed and written again.
                        let mut found = found;
                        for _ in 0..5 { change(&mut old, &left, &mut found, &mut r).unwrap() }
                        assert!(all(&mut old, &left).unwrap() == found);
                    }
                    (Err(e), None) => assert_eq!(e, Error::Damaged),
                    (Err(e), Some(_)) => panic!("seed {seed}: nothing left, {e:?}"),
                }
            }
            if r.below(8) == 0 {
                assert_eq!(s.begin().unwrap().unwrap().pages, batch.pages, "a retry is the same batch");
            }
            writes(&mut disk, &s, usize::MAX);
            disk.flush();
            s.finish(&batch);
            durable = Some(next);
            assert!(s.pages() <= limit);
        }
        assert!(all(&mut s, &disk).unwrap() == model);
        let mut again = disk.open(limit).unwrap();
        assert!(Some(all(&mut again, &disk).unwrap()) == durable);
    }
}

fn write(s: &mut Store<Heap>, disk: &mut Disk) -> usize {
    let Some(batch) = with(s, &disk.clone(), &mut 0, |s| s.begin()).unwrap() else { return 0 };
    batch.pages.iter().for_each(|n| disk.waiting.push((*n, *s.outgoing(*n).unwrap())));
    disk.flush();
    disk.waiting.push((batch.slot, *batch.head));
    disk.flush();
    s.finish(&batch);
    batch.pages.len() + 1
}

/// The former state is there when the last head cannot be read, and an error
/// when both cannot.
#[test]
fn the_other_head_counts_when_one_is_damaged() {
    let mut r = Random(5);
    let (mut disk, mut model) = (Disk::default(), Model::new());
    let mut s = Store::create(Heap, 4000, 1 << 20).unwrap();
    let mut former = Model::new();
    for round in 1..=12u32 {
        former = model.clone();
        for _ in 0..80 { change(&mut s, &disk, &mut model, &mut r).unwrap() }
        write(&mut s, &mut disk);
        if round == 1 { continue }
        let mut bad = disk.clone();
        bad.safe.get_mut(&(round % 2)).unwrap()[200] ^= 1;
        let mut old = bad.open(4000).expect("the other head");
        assert!(all(&mut old, &bad).unwrap() == former, "round {round}");
        bad.safe.get_mut(&(1 - round % 2)).unwrap().fill(0);
        assert!(matches!(bad.open(4000), Err(Error::Damaged)));
        assert!(bad.safe.iter().any(|(n, b)| libregstore::commit_of(b, *n) > 1));
    }
    assert!(former != model);
}

/// Damaged files give an error or data, never a panic or an endless search.
#[test]
fn damaged_files_are_refused() {
    let mut r = Random(77);
    let (mut disk, mut model) = (Disk::default(), Model::new());
    let mut s = Store::create(Heap, 4000, 1 << 20).unwrap();
    for _ in 0..1500 { change(&mut s, &disk, &mut model, &mut r).unwrap() }
    write(&mut s, &mut disk);
    let pages: Vec<u32> = disk.safe.keys().copied().collect();
    let mut refused = 0;
    for round in 0..3000 {
        let mut bad = disk.clone();
        let on_purpose = round % 2 == 0;
        for _ in 0..1 + r.below(3) {
            let n = pages[r.below(pages.len())];
            let page = bad.safe.get_mut(&n).unwrap();
            match if on_purpose { 2 } else { r.below(2) } {
                0 => page[r.below(PAGE)] ^= 1 << r.below(8),
                1 => page[r.below(8) * 512..][..512].fill(0),
                _ => {
                    // Damage behind a right checksum: a file made on purpose
                    let at = 8 + if r.below(2) == 0 { r.below(60) } else { r.below(PAGE - 8) };
                    page[at] = r.next() as u8;
                    let sum = crc(&page[4..]);
                    page[..4].copy_from_slice(&sum.to_le_bytes());
                }
            }
        }
        let Ok(mut s) = bad.open(4000) else { refused += 1; continue };
        if !on_purpose {
            // By chance: the right data, or an error. Never wrong data.
            match all(&mut s, &bad) {
                Ok(found) => assert!(found == model, "round {round}: wrong data"),
                Err(e) => { assert_eq!(e, Error::Damaged); refused += 1 }
            }
        }
        let mut steps = 0;
        let mut from = Vec::new();
        loop {
            steps += 1;
            assert!(steps < 20_000, "round {round}: an endless search");
            match with(&mut s, &bad, &mut 0, |s| Ok(s.seek(&from)?.map(|(k, _)| k.to_vec()))) {
                Ok(Some(k)) => { from = k; from.push(0) }
                Ok(None) => break,
                Err(e) => { assert_eq!(e, Error::Damaged); break }
            }
        }
        let mut m = model.clone();
        for _ in 0..20 {
            let (k, v) = (key(&mut r), value(&mut r));
            let _ = with(&mut s, &bad, &mut 0, |s| s.put(&k, &v));
            let gone = m.pop_first().unwrap().0;
            let _ = with(&mut s, &bad, &mut 0, |s| s.remove(&gone));
        }
        let _ = with(&mut s, &bad, &mut 0, |s| s.begin().map(|_| ()));
    }
    // Only damage to a page of the bitmap or to a sector of zeros goes unseen.
    println!("{refused} of 1500 files with damage by chance were refused");
    assert!(refused > 1200);
}
fn crc(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0u32, |c, b| (0..8).fold(c ^ u32::from(*b), |c, _| if c & 1 != 0 { 0x82f6_3b78 ^ (c >> 1) } else { c >> 1 }))
}

/// A full file stays readable and can be cleared.
#[test]
fn a_full_file_can_be_cleared() {
    let mut disk = Disk::default();
    let mut s = Store::create(Heap, 4000, 400).unwrap();
    let mut n = 0u32;
    loop {
        match with(&mut s, &disk, &mut 0, |s| s.put(&n.to_be_bytes(), &[7; 500])) {
            Ok(()) => n += 1,
            Err(Error::Space) => break,
            Err(e) => panic!("{e:?}"),
        }
        if n % 50 == 0 { write(&mut s, &mut disk); }
    }
    assert!(n > 1000);
    write(&mut s, &mut disk);
    for i in 0..n {
        assert!(with(&mut s, &disk, &mut 0, |s| s.remove(&i.to_be_bytes())).unwrap());
        if i % 20 == 0 { write(&mut s, &mut disk); }
    }
    write(&mut s, &mut disk);
    assert!(all(&mut s, &disk).unwrap().is_empty());
    with(&mut s, &disk, &mut 0, |s| s.put(b"again", &[1; 5000])).unwrap();
}

/// The size of an Office installation: numbers for the design, not a limit
#[test]
fn many_small_records() {
    let (mut disk, mut r) = (Disk::default(), Random(5));
    let mut s = Store::create(Heap, 4096, 1 << 20).unwrap();
    let mut written = 0;
    let start = std::time::Instant::now();
    let mut keys = Vec::new();
    for i in 0..56_000u64 {
        let mut k = (i / 2).to_be_bytes().to_vec();
        k.push(2);
        k.extend((0..24).map(|_| r.next() as u8));
        with(&mut s, &disk, &mut 0, |s| s.put(&k, &[3; 71])).unwrap();
        keys.push(k);
        if i % 2000 == 0 { written += write(&mut s, &mut disk); }
    }
    written += write(&mut s, &mut disk);
    let made = start.elapsed();
    let mut s = disk.open(4096).unwrap();
    let mut reads = 0;
    let start = std::time::Instant::now();
    for k in &keys { assert!(with(&mut s, &disk, &mut reads, |s| Ok(s.get(k)?.is_some())).unwrap()) }
    println!("file {} pages, written {written} pages in {made:?}; {reads} pages read for {} records in {:?}", s.size(), keys.len(), start.elapsed());
    let (first, mut more) = (reads, 0);
    for k in &keys[..1000] {
        let mut missing = k.clone();
        missing.push(9);
        assert!(!with(&mut s, &disk, &mut more, |s| Ok(s.get(&missing)?.is_some())).unwrap());
    }
    assert_eq!(more, 0, "what is not there needs no reading either");
    assert!(first < 4096 && s.size() < 4096);
}
