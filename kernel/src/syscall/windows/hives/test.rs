//! One file with keys on an exFAT volume in memory
use super::disk::Disk;
use super::import::import;
use super::Owner;
use crate::fs::file::FileFlags;
use crate::fs::exfat::links_test::{self, Random};
use crate::fs::vfs::{self, extent_test::{on_test_disk, on_test_volume, remount, MOUNT}, FsError};
use crate::kunit::TestContext;
use crate::sync::spinlock::Spinlock;
use alloc::{format, vec, vec::Vec};
use core::sync::atomic::{AtomicU32, Ordering};
use libregstore::Found;

/// Pages in memory. The library tests less memory than a file has.
const LIMIT: usize = 240;
const NOW: u64 = 0x1dc_0000_0000_0000;

fn put(disk: &Disk, path: &str, data: &[u8]) -> Result<(), u32> {
    disk.change(data.len(), || disk.commit(), |h| h.put(path.as_bytes(), [data, &[]], false, NOW))
}
fn make(disk: &Disk, path: &str) -> Result<(), u32> {
    disk.change(0, || disk.commit(), |h| h.make(path.as_bytes(), NOW))
}
fn get(disk: &Disk, path: &str) -> Result<Vec<u8>, u32> {
    let mut out = vec![0; 1 << 17];
    let n = disk.read(|h| h.read(path.as_bytes(), 0, &mut out))?;
    out.truncate(n);
    Ok(out)
}
fn file(path: &str, data: &[u8]) -> Result<(), u32> {
    let flags = FileFlags { write: true, create: true, truncate: true, ..FileFlags::READ_ONLY };
    let write = || {
        let fd = vfs::open_posix(path, flags, None)?;
        let done = vfs::write_at(fd, 0, data);
        vfs::close(fd)?;
        done.map(|_| ())
    };
    write().map_err(|_: FsError| 1)
}

/// Changes outlive the next opening, but only what a commit has written.
fn stays() -> Result<Vec<bool>, u32> {
    let path = format!("{MOUNT}/hive");
    let (disk, empty) = Disk::open(&path, LIMIT)?;
    disk.complete()?;
    make(&disk, "K8")?;
    let data: Vec<u8> = (0..60_000u32).map(|i| (i * 7 + (i >> 8)) as u8).collect();
    for i in 0..150u32 {
        make(&disk, &format!("K8\\Kkey{i:04}"))?;
        put(&disk, &format!("K8\\Kkey{i:04}\\Vdata"), &data[i as usize..i as usize + 3500])?;
    }
    put(&disk, "K8\\Vlong", &data)?;
    let limited = disk.pages() <= LIMIT;
    disk.commit()?;
    let quiet = !disk.waits();
    put(&disk, "K8\\Vlost", b"x")?;
    let waits = disk.waits();
    let seen = get(&disk, "K8\\Vlost")? == b"x";
    drop(disk);
    let (disk, again) = Disk::open(&path, LIMIT)?;
    let mut same = get(&disk, "K8\\Vlong")? == data;
    for i in 0..150 {
        same &= get(&disk, &format!("K8\\KKEY{i:04}\\Vdata"))? == data[i..i + 3500];
    }
    let lost = get(&disk, "K8\\Vlost") == Err(2);
    let errors = get(&disk, "K8\\Knone\\Vx") == Err(3) && make(&disk, "K8\\Kkey0001") == Err(183)
        && disk.change(0, || disk.commit(), |h| h.remove(b"K8\\Kkey0001", NOW)) == Err(145);
    drop(disk);
    // A damaged page is an error, and nothing else.
    let fd = vfs::open_posix(&path, FileFlags { write: true, ..FileFlags::READ_ONLY }, None).map_err(|_| 1u32)?;
    let size = vfs::fstat(fd).map_err(|_| 1u32)?.1;
    for at in (2 * 4096..size).step_by(4096) {
        vfs::write_at(fd, at + 100, &[0xa5; 16]).map_err(|_| 1u32)?;
    }
    vfs::close(fd).map_err(|_| 1u32)?;
    let damaged = match Disk::open(&path, LIMIT) {
        Ok((disk, _)) => get(&disk, "K8\\Vlong") == Err(1015),
        Err(e) => e == 1015,
    };
    Ok(vec![empty && !again, limited, quiet && waits && seen, same, lost, errors, damaged])
}

/// On a full disk nothing is accepted that cannot be stored, and removing
/// makes room again.
fn full() -> Result<Vec<bool>, u32> {
    let path = format!("{MOUNT}/full");
    let (disk, _) = Disk::open(&path, LIMIT)?;
    disk.complete()?;
    make(&disk, "K8")?;
    // More than the file has at first
    let long = vec![9u8; 70_000];
    for i in 0..14 {
        put(&disk, &format!("K8\\Vlong{i}"), &long)?;
    }
    let grows = disk.commit().is_ok() && vfs::stat(&path).is_ok_and(|s| s.size > 1 << 20);
    let flags = FileFlags { write: true, create: true, ..FileFlags::READ_ONLY };
    let fd = vfs::open_posix(&format!("{MOUNT}/rest"), flags, None).map_err(|_| 1u32)?;
    let (mut size, mut step) = (0u64, 1u64 << 20);
    while step >= 512 {
        if vfs::ftruncate_to(fd, size + step).is_ok() { size += step } else { step /= 2 }
    }
    let _ = vfs::close(fd);
    let data = [7u8; 3000];
    let mut count = 0;
    let end = loop {
        match put(&disk, &format!("K8\\V{count:05}"), &data) {
            Ok(()) if count < 9000 => count += 1,
            Ok(()) => break 0,
            Err(e) => break e,
        }
    };
    let accepted = disk.commit().is_ok();
    drop(disk);
    let (disk, _) = Disk::open(&path, LIMIT)?;
    let there = |disk: &Disk, n: u32| (0..n).all(|i| get(disk, &format!("K8\\V{i:05}")) == Ok(data.to_vec()));
    let kept = there(&disk, count) && get(&disk, &format!("K8\\V{count:05}")) == Err(2);
    let refused = put(&disk, "K8\\Vmore", &data) == Err(112);
    let mut removed = true;
    for i in count / 2..count {
        removed &= disk.change(0, || disk.commit(), |h| h.remove(format!("K8\\V{i:05}").as_bytes(), NOW)).is_ok();
    }
    removed &= disk.commit().is_ok();
    let again = put(&disk, "K8\\Vmore", &data).is_ok() && disk.commit().is_ok();
    drop(disk);
    let (disk, _) = Disk::open(&path, LIMIT)?;
    let left = there(&disk, count / 2) && get(&disk, "K8\\Vmore")? == data && get(&disk, &format!("K8\\V{:05}", count - 1)) == Err(2);
    Ok(vec![grows, end == 112 && count > 20, accepted, kept, refused, removed, again && left])
}

/// The folders of older versions. An interrupted takeover begins again.
fn takes_over() -> Result<Vec<bool>, u32> {
    let (old, path) = (format!("{MOUNT}/old"), format!("{MOUNT}/taken"));
    for dir in ["", "/800000026", "/800000026/KSoft", "/800000026/KSoft/KSub", "/80000001-000003E8", "/80000001-000003E8/KMine"] {
        vfs::mkdir(&format!("{old}{dir}")).map_err(|_| 1u32)?;
    }
    for (name, data) in [("800000026/KSoft/VName", &b"\x01\0\0\0a\0"[..]), ("800000026/KSoft/S", b"\0\0\0\0list"),
        ("800000026/KSoft/KSub/V", b"\x04\0\0\0abcd"), ("800000026/KSoft/other", b"?"), ("80000001-000003E8/KMine/V", b"\x04\0\0\0")] {
        file(&format!("{old}/{name}"), data)?;
    }
    let (disk, _) = Disk::open(&path, LIMIT)?;
    put(&disk, "Khalf", b"").err();
    make(&disk, "Khalf")?;
    disk.commit()?;
    drop(disk);
    let (disk, empty) = Disk::open(&path, LIMIT)?;
    let begins = empty && disk.read(|h| h.find(b"Khalf")) == Err(2);
    let count = import(&disk, &old, |hive| Owner::of(hive) == Some(Owner::Machine))?;
    disk.complete()?;
    drop(disk);
    let (disk, empty) = Disk::open(&path, LIMIT)?;
    let found = get(&disk, "K800000026\\Ksoft\\Vname")? == b"\x01\0\0\0a\0" && get(&disk, "K800000026\\KSOFT\\S")? == b"\0\0\0\0list"
        && get(&disk, "K800000026\\KSoft\\KSub\\V")? == b"\x04\0\0\0abcd" && matches!(disk.read(|h| h.find(b"K800000026")), Ok(Found::Key { .. }));
    let other = disk.read(|h| h.find(b"K80000001-000003E8")) == Err(2);
    let stay = vfs::read_file_to_vec(&format!("{old}/800000026/KSoft/VName")).is_ok();
    Ok(vec![begins, !empty && count == [2, 3, 1], found, other, stay])
}

/// Fails after `left` writes. Everything goes on, but `image` stays as the
/// disk was, and `stored` is the last step that was reported as stored then.
struct Power { left: usize, random: Random, step: u32, stored: u32, image: Vec<u8> }
static POWER: Spinlock<Power> = Spinlock::new(Power { left: 0, random: Random(1), step: 0, stored: 0, image: Vec::new() });

/// How often it did
static FAILURES: AtomicU32 = AtomicU32::new(0);

fn write_until_failure(disk: u8, lba: u32, count: u32, data: &[u8]) -> bool {
    let done = links_test::write(disk, lba, count, data);
    let mut guard = POWER.lock();
    let power = &mut *guard;
    if power.left > 0 {
        power.left -= 1;
        if power.left == 0 {
            power.image = links_test::after_power_failure(&mut power.random);
            power.stored = power.step;
        }
    }
    done
}

/// The power fails at any write. All steps that were reported as stored are
/// there, no step is there in part, and none is missing before another one.
fn power_fails(seed: u64) -> Result<bool, u32> {
    const STEPS: u32 = 24;
    let path = format!("{MOUNT}/power");
    let data = |step: u32, n: usize| -> Vec<u8> { (0..n).map(|i| (i as u32 * 13 + step * 7 + (i as u32 >> 8)) as u8).collect() };
    let (disk, _) = Disk::open(&path, LIMIT)?;
    make(&disk, "K8")?;
    put(&disk, "K8\\Vstep", &0u32.to_le_bytes())?;
    disk.complete()?;
    let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    {
        let mut power = POWER.lock();
        *power = Power { left: 1 + random.below(140), random: Random(random.0), step: 0, stored: 0, image: Vec::new() };
    }
    for step in 1..=STEPS {
        put(&disk, &format!("K8\\V{step:05}"), &data(step, 200 + step as usize * 900))?;
        put(&disk, "K8\\Vlong", &data(step, 30_000))?;
        put(&disk, "K8\\Vstep", &step.to_le_bytes())?;
        if random.below(3) > 0 {
            disk.commit()?;
            POWER.lock().step = step;
        }
    }
    drop(disk);
    let (image, stored) = {
        let mut power = POWER.lock();
        power.left = 0;
        (core::mem::take(&mut power.image), power.stored)
    };
    if image.is_empty() {
        return Ok(true); // There were fewer writes.
    }
    FAILURES.fetch_add(1, Ordering::Relaxed);
    remount(image).map_err(|_| 1u32)?;
    let (disk, empty) = Disk::open(&path, LIMIT)?;
    let step = get(&disk, "K8\\Vstep")?;
    let step = u32::from_le_bytes([step[0], step[1], step[2], step[3]]);
    let mut good = !empty && step >= stored && (step == 0 || get(&disk, "K8\\Vlong")? == data(step, 30_000));
    for i in 1..=STEPS {
        let found = get(&disk, &format!("K8\\V{i:05}"));
        good &= if i <= step { found? == data(i, 200 + i as usize * 900) } else { found == Err(2) };
    }
    // It can be changed as before.
    good &= put(&disk, "K8\\Vafter", b"1").is_ok() && disk.commit().is_ok();
    if !good {
        crate::serial_println!("    power failure {}: step {}, stored {}", seed, step, stored);
    }
    Ok(good)
}

pub(crate) fn test(ctx: &mut TestContext) {
    let mut survived = true;
    for seed in 1..=60 {
        survived &= match on_test_disk(links_test::read, write_until_failure, || power_fails(seed)) {
            Some(Ok(good)) => good,
            other => {
                crate::serial_println!("    power failure {}: {:?}", seed, other);
                false
            }
        };
    }
    let failures = FAILURES.swap(0, Ordering::Relaxed);
    ctx.expect_true(failures > 40, "the power fails while something is written");
    ctx.expect_true(survived, "a power failure loses nothing that was reported as stored");
    let owner = |hive: &str| Owner::of(hive);
    ctx.expect_true(owner("800000026") == Some(Owner::Machine) && owner("80000003") == Some(Owner::Machine)
        && owner("80000001-000003E8") == Some(Owner::User(1000)), "the first part of a path names the owner");
    ctx.expect_true(["", "8000000", "80000001-3E8", "80000001-00010000", "80000001-000003E8x", "A1234", "../x"].iter().all(|h| owner(h).is_none()),
        "other names belong to nobody");
    let hidden = |p: &str| super::hidden(p);
    ctx.expect_true(hidden("/System/var/wxe/registry/machine") && hidden("/system/VAR/wxe/Registry/x") && !hidden("/System/var/wxe/registry")
        && !hidden("/System/var/wxe/registry2/x") && !hidden("/System/var/wxe/drive_c/x"), "programs do not see the files");
    let fixed = |p: &str| super::fixed(p);
    ctx.expect_true(fixed("/System/var/wxe/registry") && fixed("/System/var/wxe/") && fixed("/system") && !fixed("/")
        && !fixed("/System/var/wx") && !fixed("/System/var/wxe/drive_c"), "their folder keeps its place");
    let mut run = |what: &str, names: &[&str], f: fn() -> Result<Vec<bool>, u32>| match on_test_volume(f) {
        Some(Ok(checks)) => {
            for (ok, name) in checks.into_iter().zip(names) {
                ctx.expect_true(ok, name);
            }
        }
        Some(Err(e)) => {
            crate::serial_println!("    {}: error {}", what, e);
            ctx.expect_true(false, "changes of the test");
        }
        None => ctx.expect_true(false, "volume for the test"),
    };
    run("stays", &["a new file is empty, an old one is not", "memory stays below the limit", "changes are visible at once and wait",
        "everything written is there after opening", "what was not written is not", "errors are those of Windows", "damage is reported"], stays);
    run("full disk", &["the file grows", "a full disk refuses changes", "everything accepted can be written", "and is there after opening",
        "reading goes on, changes stay refused", "removing works", "and makes room"], full);
    run("takes over", &["an interrupted takeover begins again", "it counts what it takes", "keys, values and lists are there",
        "not those of others", "the old files stay"], takes_over);
}
