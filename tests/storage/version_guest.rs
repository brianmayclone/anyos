//! Guest part of `version_guest.py`, on a private overlay. Version history of
//! files below /Users while programs save, and on a full disk.
#![no_std]
#![no_main]

use alloc::{format, string::String, vec, vec::Vec};
use anyos_std::fs::{self, versions, File, Read, Write};
use anyos_std::{println, process, sys::uptime_ms};

anyos_std::entry!(main);

const ROOT: &str = "/Users/root/Versions3203";
const MARK: u32 = 0x3352_4556;
/// Saved by renaming a new file, by emptying, and by way of a backup
const KINDS: [&str; 3] = ["ren", "cut", "bak"];
const EACH: u32 = 4;
const MIB: usize = 1 << 20;

fn configure() {
    switch(true);
}

fn switch(enabled: bool) {
    // Every save is an edit of its own.
    versions::configure(&versions::Settings { enabled, merge_seconds: 0, largest_file: 1 << 30 }).unwrap();
}

/// Each sector names its file and its generation, so a mixture shows.
fn content(owner: u32, generation: u32, bytes: usize) -> Vec<u8> {
    let mut data = vec![0u8; bytes];
    for (at, sector) in data.chunks_exact_mut(512).enumerate() {
        for (place, word) in sector.chunks_exact_mut(4).zip([MARK, owner, generation, at as u32]) {
            place.copy_from_slice(&word.to_le_bytes());
        }
    }
    data
}

fn write(path: &str, data: &[u8]) {
    let mut file = File::create(path).unwrap();
    // One call takes 256 MiB at most.
    data.chunks(64 * MIB).for_each(|part| file.write_all(part).unwrap());
    file.finish().unwrap();
}

fn load(seconds: u32) {
    configure();
    assert_eq!(fs::mkdir(ROOT), 0);
    let start = uptime_ms();
    let mut generation = 0;
    while uptime_ms().wrapping_sub(start) < seconds * 1000 {
        generation += 1;
        for owner in 0..KINDS.len() as u32 * EACH {
            let kind = (owner / EACH) as usize;
            let path = format!("{ROOT}/{}{owner}.txt", KINDS[kind]);
            let data = content(owner, generation, (1 + generation as usize * 37 % 60) * 512);
            match kind {
                0 => {
                    let new = format!("{path}.new");
                    write(&new, &data);
                    assert_eq!(fs::rename(&new, &path), 0);
                }
                1 => write(&path, &data),
                _ => {
                    let backup = format!("{path}~");
                    assert!(generation == 1 || fs::rename(&path, &backup) == 0);
                    write(&path, &data);
                    assert!(generation == 1 || fs::unlink(&backup) == 0);
                }
            }
        }
        // Who writes a generation has the sync of the last one behind it.
        fs::sync();
        if generation == 3 {
            println!("VG3203 BUSY");
        }
    }
    let history = versions::list(&format!("{ROOT}/ren0.txt")).unwrap().len();
    println!("VG3203 LOAD_OK generations={generation} history={history}");
}

fn same(file: &mut File, want: &[u8]) -> bool {
    let mut data = vec![0u8; want.len()];
    let mut at = 0;
    while at < data.len() {
        let end = want.len().min(at + 64 * MIB);
        match file.read(&mut data[at..end]) {
            Ok(n) if n > 0 => at += n,
            _ => return false,
        }
    }
    data == want
}

/// Free space as programs see it, what versions take of it, and what is fixed
fn space(stage: &str) -> [i64; 3] {
    let usage = versions::usage("/").unwrap();
    let free = fs::statfs("/").unwrap().free_bytes as i64;
    println!("VG3203 {stage} free={free} reclaimable={} fixed={}", usage.reclaimable, usage.fixed);
    [free, usage.reclaimable as i64, usage.fixed as i64]
}

fn full() {
    configure();
    assert_eq!(fs::mkdir(ROOT), 0);
    // Other programs of the system write as well.
    let near = |a: i64, b: i64| (a - b).abs() < 8 * MIB as i64;
    let size = 32 * MIB;
    let (file, system) = (format!("{ROOT}/file.txt"), format!("{ROOT}/system.txt"));
    write(&system, &content(90, 1, 16 * MIB));
    let empty = space("empty");
    for generation in 1..=5 {
        write(&file, &content(80, generation, size));
    }
    versions::keep(&system, 7, 1).unwrap();
    write(&system, &content(90, 2, 4096));
    fs::sync();
    let history = versions::list(&file).unwrap();
    assert_eq!(history.len(), 4);
    let ready = space("ready");
    assert!(near(ready[1] - empty[1], 4 * size as i64) && near(ready[2] - empty[2], 16 * MIB as i64));
    // Only the file itself and nothing of its history takes free space.
    assert!(near(empty[0] - ready[0], size as i64));
    let mut open = versions::open(&file, history[0].id).unwrap();
    let pinned = space("open");
    assert!(near(ready[0] - pinned[0], size as i64) && near(pinned[2] - ready[2], size as i64));

    let fill = format!("{ROOT}/fill.bin");
    let mut writer = File::create(&fill).unwrap();
    // Versions have to go for the last part only. What takes long before that
    // is the disk or the host.
    let shortage = pinned[0] - pinned[1] - 1280 * MIB as i64;
    let (mut written, mut longest) = (0i64, [(0, 0i64); 2]);
    for block in [4 * MIB, 4096] {
        let data = content(70, 1, block);
        loop {
            let start = uptime_ms();
            let done = writer.write_all(&data);
            let part = &mut longest[usize::from(written >= shortage)];
            *part = (*part).max((uptime_ms().wrapping_sub(start), written));
            if done.is_err() { break; }
            written += block as i64;
        }
    }
    println!("VG3203 filled={written} shortage={shortage} longest_ms_at={longest:?}");
    let after = space("full");
    assert!(near(written, pinned[0]), "the writer did not get what statfs promised");
    assert!(near(after[0], 0) && near(after[1], 0) && near(after[2], pinned[2]));
    // Saving still works without room for a version.
    write(&system, &content(90, 3, 4096));
    assert!(same(&mut File::open(&system).unwrap(), &content(90, 3, 4096)));
    assert!(same(&mut File::open(&file).unwrap(), &content(80, 5, size)));
    assert!(same(&mut open, &content(80, 4, size)));
    drop(writer);
    assert_eq!(fs::unlink(&fill), 0);
    versions::put_back(&system, 7, 1).unwrap();
    assert!(same(&mut File::open(&system).unwrap(), &content(90, 1, 16 * MIB)));
    versions::drop_group("/", 7).unwrap();
    println!("VG3203 FULL_OK");
}

const LARGE: usize = 128 * MIB;
const LARGES: u32 = 12;

/// Large old versions, small new ones, and a disk on which an update of 700 MiB
/// only fits if some of the large ones go.
fn before_update() {
    configure();
    let _ = fs::mkdir(ROOT);
    let (large, note) = (format!("{ROOT}/large.bin"), format!("{ROOT}/note.txt"));
    for generation in 1..=LARGES {
        write(&large, &content(40, generation, LARGE));
    }
    for generation in 1..=4 {
        write(&note, &content(41, generation, 4096));
    }
    let free = space("before")[0];
    let mut writer = File::create(&format!("{ROOT}/fill.bin")).unwrap();
    let data = content(70, 1, 4 * MIB);
    for _ in 0..(free - 1300 * MIB as i64) / (4 * MIB as i64) {
        writer.write_all(&data).unwrap();
    }
    writer.finish().unwrap();
    fs::sync();
    let [free, reclaimable, _] = space("filled");
    assert!(free - reclaimable < 700 * MIB as i64, "the update would fit without versions giving way");
    println!("VG3203 BEFORE_OK");
}

/// After the start of the new system: what is kept is whole.
fn after_update() {
    let (large, note) = (format!("{ROOT}/large.bin"), format!("{ROOT}/note.txt"));
    assert!(same(&mut File::open(&large).unwrap(), &content(40, LARGES, LARGE)));
    assert!(same(&mut File::open(&note).unwrap(), &content(41, 4, 4096)));
    let history = versions::list(&note).unwrap();
    // The reserve of 3 % is free again with the large ones alone.
    let [free, ..] = space("started");
    assert!(free > 500 * MIB as i64, "this disk is too full to keep any version");
    assert_eq!(history.len(), 3, "small new versions went before large old ones");
    for (version, generation) in history.iter().zip([3, 2, 1]) {
        assert!(same(&mut versions::open(&note, version.id).unwrap(), &content(41, generation, 4096)));
    }
    let left = versions::list(&large).unwrap();
    assert!(left.len() < LARGES as usize - 1, "nothing gave way");
    println!("VG3203 large versions left: {}", left.len());
    for (version, generation) in left.iter().zip((1..LARGES).rev()) {
        assert!(same(&mut versions::open(&large, version.id).unwrap(), &content(40, generation, LARGE)));
    }
    // Below the reserve all versions go, and never the files.
    let mut writer = File::create(&format!("{ROOT}/rest.bin")).unwrap();
    let data = content(70, 2, 4 * MIB);
    for _ in 0..(free - 200 * MIB as i64) / (4 * MIB as i64) {
        writer.write_all(&data).unwrap();
    }
    writer.finish().unwrap();
    fs::sync();
    let start = uptime_ms();
    while versions::usage("/").unwrap().versions != 0 {
        assert!(uptime_ms().wrapping_sub(start) < 60_000, "versions stay below the reserve");
        process::sleep(500);
    }
    space("below");
    assert!(same(&mut File::open(&large).unwrap(), &content(40, LARGES, LARGE)));
    assert!(same(&mut File::open(&note).unwrap(), &content(41, 4, 4096)));
    println!("VG3203 AFTER_OK");
}

/// Programs that have the file open or mapped while its content goes elsewhere
fn open_files() {
    const SIZE: usize = 3 * MIB + 512;
    assert_eq!(fs::mkdir(ROOT), 0);
    // A mapping writes back through a file that is opened for each msync. All
    // of it is one edit, and the version is what was there before.
    versions::configure(&versions::Settings { enabled: true, merge_seconds: 60, largest_file: 1 << 30 }).unwrap();
    let mapped = format!("{ROOT}/mapped.txt");
    let old = content(60, 1, SIZE);
    write(&mapped, &old);
    // Linux programs of the system itself do not see /Users.
    assert!(fs::chmod_unix(ROOT, 0o777) == 0 && fs::chmod_unix(&mapped, 0o666) == 0);
    fs::sync();
    let task = process::spawn("/System/bin/lxe", &format!("lxe run --user /opt/linux_map_changes {mapped} 5"));
    assert_ne!(task, u32::MAX);
    assert_eq!(process::waitpid(task), 0, "the program with the mapping");
    let mut new = old.clone();
    new[4096] = 5;
    new[SIZE - 1] = 5;
    assert!(same(&mut File::open(&mapped).unwrap(), &new), "the changes are not in the file");
    let history = versions::list(&mapped).unwrap();
    assert_eq!(history.len(), 1, "versions of one edit by mapping");
    assert!(same(&mut versions::open(&mapped, history[0].id).unwrap(), &old), "the version has changes");
    println!("VG3203 MAPPED_OK");

    // A file of an update stays the same one for who has it open, however
    // often the step is repeated, and the new one at its place is another.
    let system = format!("{ROOT}/system.txt");
    let (first, second) = (content(61, 1, SIZE), content(61, 2, 8192));
    write(&system, &first);
    let mut reader = File::open(&system).unwrap();
    let mut writer = File::open_with(&system, fs::O_WRITE).unwrap();
    for _ in 0..3 {
        versions::keep(&system, 9, 1).unwrap();
    }
    assert!(File::open(&system).is_err());
    write(&system, &second);
    assert!(versions::keep(&system, 9, 1).is_err(), "another file took the place of the kept one");
    let change = [0xa5u8; 512];
    writer.write_all(&change).unwrap();
    writer.finish().unwrap();
    let mut changed = first;
    changed[..512].copy_from_slice(&change);
    assert!(same(&mut reader, &changed), "the open file is another one");
    assert!(same(&mut File::open(&system).unwrap(), &second), "a write went to the new file");
    versions::put_back(&system, 9, 1).unwrap();
    assert!(versions::put_back(&system, 9, 1).is_err());
    assert!(same(&mut File::open(&system).unwrap(), &changed));
    drop(reader);
    versions::drop_group("/", 9).unwrap();
    println!("VG3203 OPEN_OK");
}

/// Files of each kind in one turn of `speed`
const FILES: usize = 128;

/// Replace what is there, with versions and twice without, in changing order.
/// The two without tell how far the load of the host alone moves a result.
fn speed(rounds: u32) {
    const ORDERS: [[usize; 3]; 6] = [[0, 1, 2], [2, 1, 0], [1, 2, 0], [0, 2, 1], [2, 0, 1], [1, 0, 2]];
    assert_eq!(fs::mkdir(ROOT), 0);
    let small = content(1, 1, 4096);
    let large = content(1, 1, MIB);
    for round in 0..rounds {
        for turn in ORDERS[round as usize % 6] {
            // 0 and 2 are without versions.
            let on = turn == 1;
            switch(on);
            let folder = format!("{ROOT}/{round}-{turn}");
            assert_eq!(fs::mkdir(&folder), 0);
            let many = |prefix: &str| (0..FILES).for_each(|n| write(&format!("{folder}/{prefix}{n}.txt"), &small));
            let big = || {
                let mut file = File::create(&format!("{folder}/big.txt")).unwrap();
                (0..8).for_each(|_| file.write_all(&large).unwrap());
                file.finish().unwrap();
            };
            many("cut");
            many("ren");
            // Large files in few of the rounds: they fill the disk.
            let with_big = round % 12 < 6 && round < 60;
            if with_big { big(); }
            fs::sync();
            let time = |name: &str, work: &dyn Fn()| {
                let start = uptime_ms();
                work();
                fs::sync();
                println!("VG3203 TIME {name} {round} {turn} {}", uptime_ms().wrapping_sub(start));
            };
            time("empty", &|| many("cut"));
            time("rename", &|| (0..FILES).for_each(|n| {
                let new = format!("{folder}/new");
                write(&new, &small);
                assert_eq!(fs::rename(&new, &format!("{folder}/ren{n}.txt")), 0);
            }));
            if with_big { time("large", &|| (0..3).for_each(|_| big())); }
            let count = |name: &str| versions::list(&format!("{folder}/{name}.txt")).unwrap().len();
            let made = (0..FILES).map(|n| count(&format!("cut{n}")) + count(&format!("ren{n}"))).sum::<usize>()
                + if with_big { count("big") } else { 0 };
            assert_eq!(made, if on { 2 * FILES + 3 * usize::from(with_big) } else { 0 });
        }
    }
    println!("VG3203 SPEED_OK");
}

/// The first start still unpacks files of the system, which takes space, time
/// and order from what is checked here.
fn wait_for_quiet() {
    let (start, mut quiet) = (uptime_ms(), 0);
    while quiet < 10 {
        assert!(uptime_ms().wrapping_sub(start) < 600_000, "the system never came to rest");
        process::sleep(1000);
        let busy = fs::stat("/System/var/lxe/rootfs/opt/axe.new", &mut [0; 7]) == 0;
        quiet = if busy { 0 } else { quiet + 1 };
    }
    fs::sync();
    println!("VG3203 QUIET after {} ms", uptime_ms().wrapping_sub(start));
}

fn main() {
    wait_for_quiet();
    let mut buf = [0; 64];
    let mode = String::from(process::args(&mut buf));
    match mode.split_once(' ') {
        Some(("speed", rounds)) => speed(rounds.parse().unwrap()),
        Some(("load", seconds)) => load(seconds.parse().unwrap()),
        _ => {
            match mode.as_str() {
                "open" => open_files(),
                "full" => full(),
                "before-update" => before_update(),
                "after-update" => after_update(),
                // What init has set, without any change of it here
                "state" => {
                    let _ = fs::mkdir(ROOT);
                    let file = format!("{ROOT}/state{}.txt", uptime_ms());
                    (1..=2).for_each(|generation| write(&file, &content(50, generation, 4096)));
                    println!("VG3203 STATE {} of {}", versions::list(&file).unwrap().len(), versions::usage("/").unwrap().versions);
                }
                other => panic!("no such check: {other}"),
            }
        }
    }
}
