//! Files are saved in the ways that programs use, while the power fails at any
//! write. Every content tells its file and its number. See
//! `tests/storage/exfat_versions.rs` for how to run this.
use super::*;
use crate::host_disk::{self, disk};
use crate::time::NOW;
use std::collections::{BTreeMap as Map, BTreeSet as Set};

const ROOT_ONLY: u16 = 0xF00;

fn below(random: &mut u64, n: u64) -> u64 {
    *random ^= *random << 13;
    *random ^= *random >> 7;
    *random ^= *random << 17;
    (*random >> 20) % n
}

/// 8 bytes say which file and which number this is, the others follow from it.
fn content(file: u32, number: u32) -> Vec<u8> {
    let size = 8 + (file as usize * 3911 + number as usize * 7919) % 30_000;
    let mut data = Vec::with_capacity(size + 8);
    data.extend(file.to_le_bytes());
    data.extend(number.to_le_bytes());
    data.extend((8..size).map(|i| (i * 7 + file as usize * 31 + number as usize * 13 + (i >> 9)) as u8));
    data
}

fn which(data: &[u8]) -> Result<(u32, u32), String> {
    if data.len() < 8 { return Err(format!("only {} bytes", data.len())); }
    let (file, number) = (u32::from_le_bytes(data[..4].try_into().unwrap()), u32::from_le_bytes(data[4..8].try_into().unwrap()));
    if file > 100 || number > 100_000 || data != content(file, number) { return Err("mixed content".into()); }
    Ok((file, number))
}

fn mount(id: u8) -> ExFatFs {
    let mut fs = ExFatFs::new(u32::from(id), 0).unwrap();
    fs.careful = true;
    fs
}

fn create(fs: &mut ExFatFs, dir: u32, name: &str, data: &[u8], owner: u16) {
    fs.create_file_with_mode(dir, name, Some(0xF11), (owner, owner)).unwrap();
    let (inode, size) = fs.write_file(0, 0, data, 0).unwrap();
    fs.update_entry(dir, name, size, inode).unwrap();
}

/// Write a new file and rename it over the old one.
fn save_by_rename(fs: &mut ExFatFs, dir: u32, name: &str, data: &[u8], owner: u16) {
    create(fs, dir, "new.tmp", data, owner);
    fs.keeping(true, |fs| fs.rename_entry(dir, "new.tmp", dir, name)).unwrap();
}

/// Empty the file and write it again.
fn save_in_place(fs: &mut ExFatFs, dir: u32, name: &str, data: &[u8]) {
    fs.keeping(true, |fs| fs.truncate_file(dir, name)).unwrap();
    let (inode, size) = fs.write_file(0, 0, data, 0).unwrap();
    fs.update_entry(dir, name, size, inode).unwrap();
}

fn read(fs: &ExFatFs, inode: u32, size: u64) -> Vec<u8> {
    let mut data = vec![0; size as usize];
    let n = fs.read_file(inode, 0, &mut data).unwrap();
    data.truncate(n);
    data
}

fn history(fs: &ExFatFs, dir: u32, name: &str) -> u32 {
    mark_of(fs.place(dir, name).unwrap().set()).0
}

/// The numbers of all versions of a file, the oldest first
fn versions(fs: &ExFatFs, dir: u32, name: &str) -> Result<Vec<(u32, u32)>, String> {
    fs.versions.index.of(history(fs, dir, name)).map(|(_, version)| {
        which(&read(fs, encode_inode(version.first, version.contiguous), version.size))
    }).collect()
}

/// Flush until nothing waits any more.
fn settle(fs: &mut ExFatFs) {
    fs.hurry_versions();
    for _ in 0..4 { fs.link_barrier().unwrap(); }
    while fs.make_room() {}
    fs.link_barrier().unwrap();
    assert!(!fs.versions_unsettled());
}

/// Every cluster has one owner at most and is marked as used. Returns how many
/// have none although they are marked.
fn check_clusters(fs: &ExFatFs) -> Result<u32, String> {
    let mut used = Set::new();
    let mut take = |first: u32, count: Option<u32>, what: &str| {
        let (mut at, mut n) = (Some(first).filter(|&c| c >= 2), 0);
        while let Some(cluster) = at.filter(|_| count != Some(n)) {
            if fs.is_cluster_free_idx(cluster - 2) { return Err(format!("{what}: cluster {cluster} is marked free")); }
            if !used.insert(cluster) { return Err(format!("{what}: cluster {cluster} has two owners")); }
            n += 1;
            at = fs.next_cluster(cluster);
        }
        if count.is_some_and(|count| count != n) { return Err(format!("{what}: {n} clusters of {count:?}")); }
        Ok(())
    };
    take(2, Some((fs.bitmap.len() as u32).div_ceil(4096)), "bitmap")?;
    take(fs.root_cluster, None, "root")?;
    let mut folders = vec![fs.root_cluster];
    let mut leftover = 0;
    while let Some(folder) = folders.pop() {
        let mut found = Vec::new();
        links::each_entry(&fs.read_dir_raw(folder).unwrap(), |_, set, attributes, first| {
            let name = ExFatFs::utf16_to_string(&ExFatFs::collect_name(set, 0, set[1], set[35] as usize));
            let size = u64::from_le_bytes(set[56..64].try_into().unwrap());
            found.push((name, attributes & ATTR_DIRECTORY != 0, first, set[33] & FLAG_CONTIGUOUS != 0, size));
        });
        for (name, is_folder, first, contiguous, size) in found {
            if contiguous { return Err(format!("{name} without a chain")); }
            // An interrupted rename can leave both names, see `rename_to_free`.
            if name == "new.tmp" { leftover = first; continue; }
            take(first, (!is_folder).then(|| size.div_ceil(4096) as u32), &name)?;
            if is_folder { folders.push(first); }
        }
    }
    if leftover >= 2 && !used.contains(&leftover) {
        let mut at = Some(leftover);
        while let Some(cluster) = at {
            if fs.is_cluster_free_idx(cluster - 2) || !used.insert(cluster) { return Err(format!("new.tmp: cluster {cluster}")); }
            at = fs.next_cluster(cluster);
        }
    }
    Ok(fs.cluster_count - fs.count_free_clusters() - used.len() as u32)
}

fn new_volume(clusters: u32, seed: u64) -> (u8, ExFatFs) {
    let id = host_disk::attach(host_disk::format(clusters), seed);
    let mut fs = mount(id);
    fs.enable_versions().unwrap();
    fs.link_barrier().unwrap();
    (id, fs)
}

fn wait(seconds: u64) { NOW.set(NOW.get() + seconds); }

#[test]
fn both_ways_to_save_keep_the_old_content() {
    let (id, mut fs) = new_volume(2000, 1);
    let root = fs.root_cluster;
    create(&mut fs, root, "a", &content(1, 0), 5);
    create(&mut fs, root, "b", &content(2, 0), 5);
    for number in 1..6 {
        wait(100);
        save_by_rename(&mut fs, root, "a", &content(1, number), 5);
        save_in_place(&mut fs, root, "b", &content(2, number));
    }
    let wanted = |file| (0..5).map(|number| (file, number)).collect::<Vec<_>>();
    assert_eq!(versions(&fs, root, "a").unwrap(), wanted(1), "before they are on the disk");
    settle(&mut fs);
    assert_eq!(check_clusters(&fs).unwrap(), 0);
    fs.finish().unwrap();
    host_disk::pass(id);
    host_disk::flush(id);
    let fs = mount(id);
    for (name, file) in [("a", 1), ("b", 2)] {
        assert_eq!(versions(&fs, root, name).unwrap(), wanted(file), "after mounting again");
        let (_, version) = fs.versions.index.newest(history(&fs, root, name)).unwrap();
        assert_eq!((version.uid, version.mode), (5, 0xF11));
        assert!(version.saved.abs_diff(NOW.get() as u32) < 3 && version.modified + 90 < version.saved);
    }
    assert!(fs.versions.records.as_ref().unwrap().live().is_empty());
    assert!(fs.read_dir(root).unwrap().iter().all(|entry| !entry.name.starts_with('.')), "the store is in the list");
    assert!(links::hidden("/mnt/.anyOS-Versions/3") && !links::hidden("/a/.anyos-versions2"));
    host_disk::detach(id);
}

#[test]
fn one_version_for_each_edit_and_none_if_not_wanted() {
    let (id, mut fs) = new_volume(2000, 2);
    let root = fs.root_cluster;
    create(&mut fs, root, "a", &content(1, 0), 5);
    for number in 1..10 { save_by_rename(&mut fs, root, "a", &content(1, number), 5); wait(5); }
    assert_eq!(versions(&fs, root, "a").unwrap(), [(1, 0)]);
    wait(60);
    save_by_rename(&mut fs, root, "a", &content(1, 10), 5);
    assert_eq!(versions(&fs, root, "a").unwrap(), [(1, 0), (1, 9)]);
    wait(100);
    fs.truncate_file(root, "a").unwrap();
    assert_eq!(versions(&fs, root, "a").unwrap(), [(1, 0), (1, 9)], "the VFS did not ask for it");
    settle(&mut fs);
    assert_eq!(check_clusters(&fs).unwrap(), 0);
    host_disk::detach(id);
}

#[test]
fn history_follows_the_file_but_not_to_another_owner() {
    let (id, mut fs) = new_volume(2000, 3);
    let root = fs.root_cluster;
    let other = fs.create_dir(root, "other").unwrap();
    for (name, file) in [("a", 1), ("b", 2), ("c", 3)] { create(&mut fs, root, name, &content(file, 0), 5); }
    wait(100);
    for (name, file) in [("a", 1), ("b", 2), ("c", 3)] { save_by_rename(&mut fs, root, name, &content(file, 1), 5); }
    fs.rename_entry(root, "a", other, "a longer name than before.txt").unwrap();
    assert_eq!(versions(&fs, other, "a longer name than before.txt").unwrap(), [(1, 0)]);

    // Another user replaces the file: neither the old content nor older ones
    wait(100);
    save_by_rename(&mut fs, root, "b", &content(4, 0), 6);
    assert_eq!(versions(&fs, root, "b").unwrap(), []);
    fs.delete_file(root, "c").unwrap();
    settle(&mut fs);
    assert_eq!(fs.versions.index.len(), 1);
    assert_eq!(check_clusters(&fs).unwrap(), 0);
    host_disk::detach(id);
}

#[test]
fn versions_count_as_free_space() {
    let (id, mut fs) = new_volume(2000, 4);
    let root = fs.root_cluster;
    create(&mut fs, root, "a", &[1; 400_000], 5);
    settle(&mut fs);
    let (_, before) = fs.fs_stats();
    for _ in 0..3 { wait(100); save_by_rename(&mut fs, root, "a", &[1; 400_000], 5); }
    settle(&mut fs);
    assert_eq!(fs.fs_stats().1, before);
    assert_eq!(fs.free_clusters_shared.load(AtomicOrdering::Relaxed) * 4096, before);
    assert_eq!(u64::from(fs.free_clusters) * 4096, before - 3 * 98 * 4096);
    while let Some(version) = fs.versions.index.oldest() { fs.remove_version(version); }
    settle(&mut fs);
    assert_eq!((fs.fs_stats().1, u64::from(fs.free_clusters) * 4096), (before, before));
    assert_eq!(check_clusters(&fs).unwrap(), 0);
    host_disk::detach(id);
}

/// What one file looked like after each step
#[derive(Clone, Default)]
struct Past { numbers: Vec<u32>, in_place: bool }

fn power_failures(seed: u64) -> Result<usize, String> {
    const FILES: u32 = 5;
    let (id, mut fs) = new_volume(1500, seed);
    let mut random = seed.wrapping_mul(0x2545_f491_4f6c_dd1d) | 1;
    let dirs = [fs.root_cluster, fs.create_dir(fs.root_cluster, "d").unwrap()];
    let name = |file: u32| format!("f{file}{}", "x".repeat(file as usize * 9));
    let place = |file: u32| dirs[file as usize % 2];
    for file in 0..FILES { create(&mut fs, place(file), &name(file), &content(file, 0), 5); }
    settle(&mut fs);
    if let Some(disk) = disk(id).as_mut() { disk.cut_every = 40; }
    // By step: the number of each file
    let mut numbers = vec![[0u32; FILES as usize]];
    for step in 1..40usize {
        if let Some(disk) = disk(id).as_mut() { disk.step = step; }
        wait(70);
        let mut now = *numbers.last().unwrap();
        let file = below(&mut random, FILES.into()) as u32;
        let number = now[file as usize] + 1;
        match below(&mut random, 10) {
            0..=3 => save_by_rename(&mut fs, place(file), &name(file), &content(file, number), 5),
            4..=7 => save_in_place(&mut fs, place(file), &name(file), &content(file, number)),
            8 => { fs.flush_metadata().unwrap(); host_disk::pass(id); continue_with(&mut numbers, now); continue }
            _ => { fs.link_barrier().unwrap(); continue_with(&mut numbers, now); continue }
        }
        now[file as usize] = number;
        numbers.push(now);
        if below(&mut random, 3) == 0 { fs.flush_metadata().unwrap(); }
        if below(&mut random, 3) == 0 { host_disk::pass(id); }
    }
    drop(fs);
    let mut cuts = std::mem::take(&mut disk(id).as_mut().unwrap().cuts);
    let last = disk(id).as_mut().unwrap().after_power_failure();
    cuts.push((40, last));
    host_disk::detach(id);
    let count = cuts.len();
    for (at, (step, image)) in cuts.into_iter().enumerate() {
        let id = host_disk::attach(image, seed + at as u64);
        let result = (|| {
            // As other systems find it, before anything is repaired
            let mut fs = mount(id);
            for round in 0..2 {
                check_clusters(&fs).map_err(|e| format!("round {round}: {e}"))?;
                for file in 0..FILES {
                    let (inode, _, size, ..) = fs.lookup_in_dir(place(file), &name(file)).map_err(|e| format!("f{file}: {e:?}"))?;
                    let data = read(&fs, inode, size);
                    // An emptied file is a state of its own, as without versions.
                    let current = if data.is_empty() { None } else { Some(which(&data).map_err(|e| format!("f{file}: {e}"))?) };
                    if current.is_some_and(|(owner, _)| owner != file) { return Err(format!("f{file} has a foreign content")); }
                    let kept = versions(&fs, place(file), &name(file)).map_err(|e| format!("version of f{file}: {e}"))?;
                    let end = current.map_or(kept.len() as u32, |(_, number)| number);
                    let wanted: Vec<_> = (0..end).map(|number| (file, number)).collect();
                    if kept != wanted { return Err(format!("round {round}: f{file} is {current:?} with {kept:?}")); }
                }
                settle(&mut fs);
            }
            Ok(())
        })();
        host_disk::detach(id);
        result.map_err(|e: String| format!("seed {seed}, cut {at} in step {step}: {e}"))?;
    }
    Ok(count)
}

fn continue_with<const N: usize>(numbers: &mut Vec<[u32; N]>, now: [u32; N]) { numbers.push(now); }

#[test]
fn no_loss_of_power_harms_a_file_or_loses_a_version() {
    let number = |name, other| std::env::var(name).ok().and_then(|n| n.parse().ok()).unwrap_or(other);
    let (from, seeds) = (number("FROM", 1u64), number("SEEDS", 60u64));
    let (mut count, mut failed) = (0, Vec::new());
    for seed in from..from + seeds {
        match power_failures(seed) { Ok(n) => count += n, Err(e) => failed.push(e) }
    }
    println!("{count} losses of power, {} of {seeds} runs failed", failed.len());
    assert!(failed.is_empty(), "{}", failed[..failed.len().min(5)].join("\n"));
}

/// What versions add to the writes of many small saves. Counted, not timed.
#[test]
fn saving_needs_hardly_more_flushes() {
    let run = |keep: bool| {
        let (id, mut fs) = new_volume(8000, 9);
        let root = fs.root_cluster;
        for file in 0..100 { create(&mut fs, root, &format!("f{file}"), &content(file, 0), 5); }
        settle(&mut fs);
        let before = disk(id).as_ref().map(|disk| (disk.written, disk.flushes)).unwrap();
        fs.versions.enabled = keep;
        for number in 1..11 {
            wait(100);
            for file in 0..100 { save_by_rename(&mut fs, root, &format!("f{file}"), &content(file, number), 5); }
            fs.flush_metadata().unwrap();
            host_disk::pass(id);
        }
        let after = disk(id).as_ref().map(|disk| (disk.written, disk.flushes)).unwrap();
        host_disk::detach(id);
        (after.0 - before.0, after.1 - before.1)
    };
    let (without, with) = (run(false), run(true));
    println!("sectors and flushes: {without:?} without versions, {with:?} with them");
    // Only folders of the store that grow need some.
    assert!(with.1 * 100 <= without.1 * 102 && with.0 * 100 <= without.0 * 115);
}

/// A version that is open is no free space and outlives its removal, also when
/// the file is deleted.
#[test]
fn an_open_version_stays_until_it_is_closed() {
    let (id, mut fs) = new_volume(2000, 3);
    let root = fs.root_cluster;
    create(&mut fs, root, "a", &content(1, 0), 5);
    for number in 1..4 {
        wait(100);
        save_by_rename(&mut fs, root, "a", &content(1, number), 5);
    }
    settle(&mut fs);
    let all = fs.versions_of(history(&fs, root, "a"));
    assert_eq!(all.len(), 3);
    let (open, version) = all[2];
    let data = |fs: &ExFatFs| which(&read(fs, encode_inode(version.first, version.contiguous), version.size));
    let free = fs.free_or_versions();
    fs.pin_version(open);
    assert_eq!(fs.free_or_versions(), free - u64::from(version.clusters));
    assert!(fs.versions.index.oldest() != Some(open) && fs.pinned_versions().is_empty(), "it is just being opened");
    fs.version_opened(open);
    let before = fs.pinned_versions();
    // Opened once more between the look at the open files and the release
    fs.pin_version(open);
    fs.version_opened(open);
    fs.unpin_versions(&before);
    assert_eq!(fs.pinned_versions().len(), 1);

    fs.remove_version(open);
    assert!(fs.version(open).is_none() && fs.versions_of(open.0).len() == 2);
    fs.delete_file(root, "a").unwrap();
    settle(&mut fs);
    create(&mut fs, root, "b", &vec![7; 1_000_000], 5);
    settle(&mut fs);
    assert_eq!(data(&fs).unwrap(), (1, 0), "still there for the program");
    let closed = fs.pinned_versions();
    fs.unpin_versions(&closed);
    settle(&mut fs);
    assert_eq!((fs.versions.index.len(), fs.free_or_versions()), (0, u64::from(fs.count_free_clusters())));
    assert_eq!(check_clusters(&fs).unwrap(), 0);
    host_disk::detach(id);
}

/// What is there when an old version comes back is never lost.
#[test]
fn restoring_keeps_also_what_is_young() {
    let (id, mut fs) = new_volume(2000, 4);
    let root = fs.root_cluster;
    create(&mut fs, root, "a", &content(1, 0), 5);
    save_by_rename(&mut fs, root, "a", &content(1, 1), 5);
    save_by_rename(&mut fs, root, "a", &content(1, 2), 5);
    assert_eq!(versions(&fs, root, "a").unwrap(), [(1, 0)], "one edit");
    let must = Must { history: history(&fs, root, "a"), owner: (5, 5), mode: 0xF11 };
    let restore = |fs: &mut ExFatFs, must| {
        fs.restoring(1, Some(must));
        fs.rename_over(1, false, |fs| fs.rename_entry(root, "copy", root, "a"))
    };
    create(&mut fs, root, "copy", &content(1, 0), 5);
    // Another file or other rights than those that were checked
    for wrong in [Must { history: must.history + 1, ..must }, Must { mode: 0xFFF, ..must }, Must { owner: (6, 5), ..must }, Must { owner: (5, 6), ..must }] {
        assert!(matches!(restore(&mut fs, wrong), Err(FsError::PermissionDenied)));
    }
    // A copy with other rights
    fs.create_file_with_mode(root, "copy2", Some(0xFFF), (5, 5)).unwrap();
    fs.restoring(1, Some(must));
    assert!(matches!(fs.rename_over(1, false, |fs| fs.rename_entry(root, "copy2", root, "a")), Err(FsError::PermissionDenied)));
    fs.restoring(1, None);
    // Without a place for the record the file stays as it is.
    let records = fs.versions.records.take();
    assert!(matches!(restore(&mut fs, must), Err(FsError::NoSpace)));
    fs.versions.records = records;
    let (inode, _, size, ..) = fs.lookup_in_dir(root, "a").unwrap();
    assert_eq!((which(&read(&fs, inode, size)).unwrap(), history(&fs, root, "a")), ((1, 2), must.history));
    restore(&mut fs, must).unwrap();
    assert_eq!(versions(&fs, root, "a").unwrap(), [(1, 0), (1, 2)]);
    settle(&mut fs);
    assert_eq!(check_clusters(&fs).unwrap(), 0);
    host_disk::detach(id);
}
#[path = "space_test.rs"]
mod space_test;

/// A file that is emptied again within one edit still has its last content
/// somewhere until the new one is complete.
#[test]
fn an_emptied_file_always_leaves_its_last_content() {
    let (id, mut fs) = new_volume(2000, 5);
    let root = fs.root_cluster;
    create(&mut fs, root, "a", &content(1, 0), 5);
    for number in 1..6 {
        save_in_place(&mut fs, root, "a", &content(1, number));
        let wanted: &[_] = if number == 1 { &[(1, 0)] } else { &[(1, 0), (1, number - 1)] };
        assert_eq!(versions(&fs, root, "a").unwrap(), wanted, "the start of the edit, and one spare");
    }
    settle(&mut fs);
    assert_eq!(check_clusters(&fs).unwrap(), 0);
    host_disk::detach(id);
}

/// Also not by a file whose versions have all expired, and after a crash.
#[test]
fn no_history_has_the_number_of_another_one() {
    let (mut id, mut fs) = new_volume(4000, 6);
    let root = fs.root_cluster;
    let mut seen = Set::new();
    for round in 0..4 {
        for file in 0..90 {
            let name = format!("f{round}-{file}");
            create(&mut fs, root, &name, &content(file, 0), 5);
            save_by_rename(&mut fs, root, &name, &content(file, 1), 5);
            let history = history(&fs, root, &name);
            assert!(history & HISTORY != 0 && seen.insert(history));
            fs.remove_version((history, 1));
        }
        settle(&mut fs);
        drop(fs);
        let image = host_disk::detach(id);
        id = host_disk::attach(image, 7 + round);
        fs = mount(id);
        fs.enable_versions().unwrap();
    }
    host_disk::detach(id);
}

/// When the disk fails, a version does not vanish from the list, and nobody
/// counts on its space.
#[test]
fn a_version_that_cannot_be_removed_stays() {
    let (id, mut fs) = new_volume(2000, 8);
    let root = fs.root_cluster;
    create(&mut fs, root, "a", &content(1, 0), 5);
    save_by_rename(&mut fs, root, "a", &content(1, 1), 5);
    settle(&mut fs);
    disk(id).as_mut().unwrap().broken = true;
    fs.remove_version((history(&fs, root, "a"), 1));
    disk(id).as_mut().unwrap().broken = false;
    assert_eq!(versions(&fs, root, "a").unwrap(), [(1, 0)]);
    assert_eq!((fs.versions.clusters(), fs.versions.index.oldest()), (0, None));
    host_disk::detach(id);
}

/// Somebody has the file open while it is replaced, twice.
#[test]
fn a_replaced_open_file_becomes_a_version_when_it_is_closed() {
    let (id, mut fs) = new_volume(3000, 10);
    let root = fs.root_cluster;
    create(&mut fs, root, "a", &content(1, 0), 5);
    let mut objects = Vec::new();
    for number in 1..3 {
        wait(100);
        objects.push(fs.move_to_store(root, "a").unwrap().unwrap().0);
        save_by_rename(&mut fs, root, "a", &content(1, number), 5);
    }
    wait(100);
    save_by_rename(&mut fs, root, "a", &content(1, 3), 5);
    settle(&mut fs);
    assert_eq!(versions(&fs, root, "a").unwrap(), [(1, 2)], "the others are still open");
    assert_eq!(fs.orphans(), objects);
    fs.release_objects(&objects).unwrap();
    settle(&mut fs);
    assert_eq!(versions(&fs, root, "a").unwrap(), [(1, 0), (1, 1), (1, 2)]);
    assert_eq!(check_clusters(&fs).unwrap(), 0);
    // Deleted while it is open: nothing may stay.
    let object = fs.move_to_store(root, "a").unwrap().unwrap().0;
    fs.delete_file(root, "a").unwrap();
    fs.release_objects(&[object]).unwrap();
    settle(&mut fs);
    assert_eq!((fs.versions.index.len(), check_clusters(&fs).unwrap()), (0, 0));
    host_disk::detach(id);
}

#[test]
fn a_wrong_clock_does_not_clear_everything() {
    const DAY: u64 = 86_400;
    let (id, mut fs) = new_volume(20_000, 11);
    let root = fs.root_cluster;
    for file in 0..60 { create(&mut fs, root, &format!("f{file}"), &content(file, 0), 5); }
    for number in 1..4 {
        wait(2 * DAY);
        for file in 0..60 { save_by_rename(&mut fs, root, &format!("f{file}"), &content(file, number), 5); }
        settle(&mut fs);
    }
    let count = |fs: &ExFatFs| fs.versions.index.len();
    fs.thin_versions(0);
    fs.thin_versions(600);
    assert_eq!(count(&fs), 180, "one a day is kept");
    // The clock jumps, and comes back before long.
    wait(400 * DAY);
    fs.thin_versions(4200);
    assert_eq!(count(&fs), 180);
    wait(3600);
    fs.thin_versions(7800);
    assert_eq!(count(&fs), 180 - 16);
    NOW.set(NOW.get() - 400 * DAY);
    for hour in 3..6 { wait(3600); fs.thin_versions(600 + hour * 3600); }
    assert_eq!(count(&fs), 180 - 16);
    // With a clock that is right, all expire.
    for hour in 6..80 { wait(3600 + DAY / 2); fs.versions.rounds.last = None; fs.thin_versions(600 + hour * 3600); }
    assert_eq!(count(&fs), 0);
    settle(&mut fs);
    assert_eq!(check_clusters(&fs).unwrap(), 0);
    host_disk::detach(id);
}

/// The exception to "the old content is always a version": with a full table
/// of records or an error, a file is emptied as it always was.
#[test]
fn saving_goes_on_when_no_version_is_possible() {
    let (id, mut fs) = new_volume(2000, 12);
    let root = fs.root_cluster;
    create(&mut fs, root, "a", &content(1, 0), 5);
    fs.versions.records = None;
    save_in_place(&mut fs, root, "a", &content(1, 1));
    let (inode, _, size, ..) = fs.lookup_in_dir(root, "a").unwrap();
    assert_eq!(which(&read(&fs, inode, size)).unwrap(), (1, 1));
    settle(&mut fs);
    assert_eq!((fs.versions.index.len(), check_clusters(&fs).unwrap()), (0, 0));
    host_disk::detach(id);
}

/// As the VFS does it before the first change inside a file
fn copy(fs: &mut ExFatFs, dir: u32, name: &str) -> bool {
    let (inode, _, size, ..) = fs.lookup_in_dir(dir, name).unwrap();
    let Some(mut job) = fs.begin_copy(dir, name, inode, size) else { return false };
    while !fs.copy_part(&mut job).unwrap() {}
    fs.finish_copy(job).unwrap();
    true
}

#[test]
fn a_change_inside_keeps_a_copy() {
    let (id, mut fs) = new_volume(3000, 13);
    let root = fs.root_cluster;
    // More than one part
    let old: Vec<u8> = (0..2_500_000u32).map(|i| (i % 251) as u8).collect();
    create(&mut fs, root, "a", &old, 5);
    assert!(copy(&mut fs, root, "a"));
    let (inode, _, size, ..) = fs.lookup_in_dir(root, "a").unwrap();
    fs.write_file(inode, 1000, &[255; 5000], size).unwrap();
    assert!(!copy(&mut fs, root, "a"), "the same edit");
    let (_, version) = fs.versions_of(history(&fs, root, "a"))[0];
    assert!(read(&fs, encode_inode(version.first, version.contiguous), version.size) == old);
    // The next ways of saving go on with the same history.
    wait(100);
    save_by_rename(&mut fs, root, "a", &content(1, 0), 5);
    settle(&mut fs);
    assert_eq!(fs.versions_of(history(&fs, root, "a")).len(), 2);
    assert_eq!(check_clusters(&fs).unwrap(), 0);
    // No version is given up to make room for a copy, and none is made then.
    let fill = (fs.free_clusters - 5) as usize * 4096;
    create(&mut fs, root, "b", &content(2, 20), 5);
    create(&mut fs, root, "fill", &vec![1; fill - 16 * 4096], 5);
    let count = fs.versions.index.len();
    while fs.free_clusters > 3 { fs.alloc_cluster().unwrap(); }
    assert!(!copy(&mut fs, root, "b"));
    assert_eq!(fs.versions.index.len(), count);
    host_disk::detach(id);
}

/// The copy is complete or not there, and the volume is valid at any time.
#[test]
fn a_copy_is_whole_or_missing_after_a_loss_of_power() {
    let mut seen = (0, 0);
    for seed in 1..40u64 {
        let (id, mut fs) = new_volume(1500, seed);
        let root = fs.root_cluster;
        for file in 0..3 { create(&mut fs, root, &format!("f{file}"), &content(file, 0), 5); }
        settle(&mut fs);
        disk(id).as_mut().unwrap().cut_every = 3;
        for number in 1..4 {
            wait(70);
            for file in 0..3 {
                let name = format!("f{file}");
                assert!(copy(&mut fs, root, &name));
                let (inode, _, size, ..) = fs.lookup_in_dir(root, &name).unwrap();
                // Of the same size, so that it stays one change inside
                let mut data = content(file, number);
                data.resize(size as usize, 0);
                fs.write_file(inode, 0, &data, size).unwrap();
            }
            if seed % 2 == 0 { host_disk::pass(id); } else { fs.link_barrier().unwrap(); }
        }
        drop(fs);
        let cuts = std::mem::take(&mut disk(id).as_mut().unwrap().cuts);
        host_disk::detach(id);
        for (at, (_, image)) in cuts.into_iter().enumerate() {
            let id = host_disk::attach(image, at as u64 + 1);
            let mut fs = mount(id);
            for round in 0..2 {
                check_clusters(&fs).unwrap_or_else(|e| panic!("seed {seed}, cut {at}, round {round}: {e}"));
                for file in 0..3 {
                    for (_, version) in fs.versions_of(history(&fs, root, &format!("f{file}"))) {
                        let data = read(&fs, encode_inode(version.first, version.contiguous), version.size);
                        let number = u32::from_le_bytes(data[4..8].try_into().unwrap());
                        let mut whole = content(file, number);
                        whole.resize(data.len(), 0);
                        assert!(data == whole, "seed {seed}, cut {at}: version of f{file} is mixed");
                        seen.0 += 1;
                    }
                }
                settle(&mut fs);
            }
            seen.1 += 1;
            host_disk::detach(id);
        }
    }
    println!("{} whole copies after {} losses of power", seen.0, seen.1);
    assert!(seen.0 > 100 && seen.1 > 100);
}

/// Rename to a backup, write a new file, delete the backup.
fn save_with_backup(fs: &mut ExFatFs, dir: u32, name: &str, data: &[u8], owner: u16) {
    fs.rename_entry(dir, name, dir, "backup~").unwrap();
    fs.note_renamed((dir, name), (dir, "backup~"));
    create(fs, dir, name, data, owner);
    fs.delete_file(dir, "backup~").unwrap();
}

#[test]
fn a_deleted_backup_becomes_a_version_of_the_new_file() {
    let (id, mut fs) = new_volume(3000, 14);
    let root = fs.root_cluster;
    create(&mut fs, root, "a", &content(1, 0), 5);
    for number in 1..4 {
        wait(100);
        save_with_backup(&mut fs, root, "a", &content(1, number), 5);
    }
    assert_eq!(versions(&fs, root, "a").unwrap(), [(1, 0), (1, 1), (1, 2)]);
    // Within one edit the history moves on as well.
    save_with_backup(&mut fs, root, "a", &content(1, 4), 5);
    assert_eq!(versions(&fs, root, "a").unwrap(), [(1, 0), (1, 1), (1, 2)]);
    settle(&mut fs);
    assert_eq!(check_clusters(&fs).unwrap(), 0);
    // Not for another owner, and not for a backup that is deleted later.
    wait(100);
    save_with_backup(&mut fs, root, "a", &content(1, 5), 6);
    assert_eq!(history(&fs, root, "a"), 0);
    wait(100);
    fs.rename_entry(root, "a", root, "b").unwrap();
    fs.note_renamed((root, "a"), (root, "b"));
    create(&mut fs, root, "a", &content(1, 6), 6);
    wait(100);
    fs.delete_file(root, "b").unwrap();
    settle(&mut fs);
    assert_eq!((history(&fs, root, "a"), fs.versions.index.len(), check_clusters(&fs).unwrap()), (0, 0, 0));
    host_disk::detach(id);
}

#[test]
fn a_loss_of_power_while_a_backup_is_deleted_harms_nothing() {
    let (mut count, mut left) = (0, 0);
    for seed in 1..60u64 {
        let (id, mut fs) = new_volume(1500, seed);
        let root = fs.root_cluster;
        for filler in 0..seed % 40 { fs.create_file(root, &format!("filler{filler}")).unwrap(); }
        create(&mut fs, root, "a", &content(1, 0), 5);
        settle(&mut fs);
        disk(id).as_mut().unwrap().cut_every = 2;
        for number in 1..4 {
            wait(if number == 2 { 1 } else { 100 });
            save_with_backup(&mut fs, root, "a", &content(1, number), 5);
            if seed % 2 == 0 { host_disk::pass(id); } else { fs.link_barrier().unwrap(); }
        }
        drop(fs);
        let cuts = std::mem::take(&mut disk(id).as_mut().unwrap().cuts);
        host_disk::detach(id);
        for (at, (_, image)) in cuts.into_iter().enumerate() {
            let id = host_disk::attach(image, at as u64 + 1);
            let mut fs = mount(id);
            for round in 0..2 {
                let context = format!("seed {seed}, cut {at}, round {round}");
                // An interrupted rename can leave both names of one file.
                if let Err(e) = check_clusters(&fs) { assert!(e.contains("backup~") && e.contains("two owners"), "{context}: {e}"); }
                let mut newest = None;
                for name in ["a", "backup~"] {
                    let Ok((inode, _, size, ..)) = fs.lookup_in_dir(root, name) else { continue };
                    if size == 0 { continue; }
                    newest = newest.max(Some(which(&read(&fs, inode, size)).unwrap_or_else(|e| panic!("{context}: {name}: {e}"))));
                    versions(&fs, root, name).unwrap_or_else(|e| panic!("{context}: version of {name}: {e}"));
                }
                assert!(newest.is_some(), "{context}: no content is left");
                settle(&mut fs);
            }
            // Whoever clears away what is left keeps the versions of the file.
            let both = [fs.place(root, "a"), fs.place(root, "backup~")].map(|place| place.map(|place| place.found.first_cluster).unwrap_or(0));
            if both[0] >= 2 && both[1] >= 2 && both[0] != both[1] && history(&fs, root, "a") != 0 {
                let before = versions(&fs, root, "a").unwrap();
                fs.delete_file(root, "backup~").unwrap();
                settle(&mut fs);
                assert_eq!(versions(&fs, root, "a").unwrap(), before, "seed {seed}, cut {at}");
                left += 1;
            }
            count += 1;
            host_disk::detach(id);
        }
    }
    assert!(count > 200 && left > 0);
}

#[path = "fault_test.rs"]
mod fault_test;
#[path = "limit_test.rs"]
mod limit_test;
#[path = "update_test.rs"]
mod update_test;
#[path = "two_names_test.rs"]
mod two_names_test;
