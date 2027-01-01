//! The number of versions has an end, and nobody pays for somebody else.
use super::*;

#[test]
fn the_number_of_versions_is_limited() {
    let (id, mut fs) = new_volume(4000, 31);
    let root = fs.root_cluster;
    fs.versions.limits = Limits { file: 5, user: 12, volume: 20 };
    create(&mut fs, root, "other", &content(9, 0), 6);
    for number in 1..4 { wait(100); save_by_rename(&mut fs, root, "other", &content(9, number), 6); }
    for file in 0..4 { create(&mut fs, root, &format!("f{file}"), &content(file, 0), 5); }
    for number in 1..9 {
        for file in 0..4 {
            wait(100);
            let name = format!("f{file}");
            match file {
                0 | 1 => save_by_rename(&mut fs, root, &name, &content(file, number), 5),
                2 => save_in_place(&mut fs, root, &name, &content(file, number)),
                _ => assert!(copy(&mut fs, root, &name)),
            }
            assert!(versions(&fs, root, &name).unwrap().len() <= 5);
            assert!(fs.versions.index.count_by(5) <= 12);
        }
    }
    assert_eq!(fs.versions.index.count_by(5), 12);
    assert_eq!(versions(&fs, root, "other").unwrap(), [(9, 0), (9, 1), (9, 2)]);
    // A full volume: who has none gets none.
    fs.versions.limits.volume = 15;
    create(&mut fs, root, "third", &content(8, 0), 7);
    save_by_rename(&mut fs, root, "third", &content(8, 1), 7);
    assert_eq!((fs.versions.index.count_by(7), fs.versions.index.len()), (0, 15));
    settle(&mut fs);
    assert_eq!(check_clusters(&fs).unwrap(), 0);
    host_disk::detach(id);
}

#[test]
fn open_versions_count_as_well() {
    let (id, mut fs) = new_volume(1000, 32);
    let root = fs.root_cluster;
    fs.versions.limits.user = 1;
    for file in 0..2 { create(&mut fs, root, &format!("f{file}"), &content(file, 0), 5); }
    save_by_rename(&mut fs, root, "f0", &content(0, 1), 5);
    let open = (history(&fs, root, "f0"), 1);
    fs.pin_version(open);
    fs.version_opened(open);
    save_by_rename(&mut fs, root, "f1", &content(1, 1), 5);
    let pinned = fs.pinned_versions();
    fs.unpin_versions(&pinned);
    assert_eq!((fs.versions.index.len(), fs.versions.index.count_by(5)), (1, 1));
    // Now it can go.
    wait(100);
    save_by_rename(&mut fs, root, "f1", &content(1, 2), 5);
    settle(&mut fs);
    assert_eq!((versions(&fs, root, "f0").unwrap().len(), versions(&fs, root, "f1").unwrap().len()), (0, 1));
    assert_eq!(check_clusters(&fs).unwrap(), 0);
    host_disk::detach(id);
}

/// More files at once than there are places for records. The cache of the disk
/// is rarely written meanwhile.
#[test]
fn a_burst_of_changes_loses_no_version() {
    let (id, mut fs) = new_volume(14000, 33);
    let folder = fs.create_dir(fs.root_cluster, "many").unwrap();
    for file in 0..1300 { create(&mut fs, folder, &format!("f{file}"), &content(file % 100, 0), 5); }
    settle(&mut fs);
    wait(100);
    let before = disk(id).as_ref().unwrap().flushes;
    for file in 0..1300 { save_in_place(&mut fs, folder, &format!("f{file}"), &content(file % 100, 1)); }
    println!("{} flushes for a burst", disk(id).as_ref().unwrap().flushes - before);
    let missing = (0..1300).filter(|file| versions(&fs, folder, &format!("f{file}")).unwrap().len() != 1).count();
    assert_eq!(missing, 0);
    fs.finish().unwrap();
    assert!(!fs.versions_unsettled());
    settle(&mut fs);
    assert_eq!(check_clusters(&fs).unwrap(), 0);
    host_disk::detach(id);
}

/// Programs save file by file, and each save is a pass of its own. Versions
/// must not add one place on the disk after the other to each of them.
#[test]
fn single_saves_settle_their_versions_together() {
    let mut writes = [[0; 4]; 2];
    for on in [false, true] {
        let (id, mut fs) = new_volume(20000, 34);
        disk(id).as_mut().unwrap().roomy = true;
        let folder = fs.create_dir(fs.root_cluster, "many").unwrap();
        for file in 0..512 { create(&mut fs, folder, &format!("f{file}"), &[1; 4096], 5); }
        settle(&mut fs);
        fs.versions.enabled = on;
        for way in 0..4 {
            wait(1000);
            let before = disk(id).as_ref().unwrap().requests;
            for file in 0..512 {
                let name = format!("f{file}");
                if way % 2 == 0 { save_in_place(&mut fs, folder, &name, &[2; 4096]) } else { save_by_rename(&mut fs, folder, &name, &[3; 4096], 5) }
                // Who only closes the file does not wait for its entry.
                if way < 2 || file % 32 == 31 { fs.link_barrier().unwrap(); } else { host_disk::early(id); }
                if file % 64 == 0 { wait(1); }
            }
            writes[usize::from(on)][way] = disk(id).as_ref().unwrap().requests - before;
            settle(&mut fs);
        }
        let versions = (0..512).map(|file| fs.versions.index.of(history(&fs, folder, &format!("f{file}"))).count()).sum::<usize>();
        assert_eq!(versions, if on { 2048 } else { 0 });
        assert_eq!(check_clusters(&fs).unwrap(), 0);
        host_disk::detach(id);
    }
    println!("writes for 512 saves, emptied and renamed, with a flush and without: {:?} without versions, {:?} with them", writes[0], writes[1]);
    assert!((0..4).all(|way| writes[1][way] * 100 <= writes[0][way] * 103));
}

/// Space that was reserved in a file shows what the disk had there before, if
/// anybody reads it as content. So such a file has no version, until all of it
/// is written.
#[test]
fn reserved_space_never_becomes_a_version() {
    for way in 0..3 {
        let (id, mut fs) = new_volume(3000, 35 + way);
        let root = fs.root_cluster;
        create(&mut fs, root, "secret", &vec![0x5e; 4 << 20], 6);
        settle(&mut fs);
        fs.delete_file(root, "secret").unwrap();
        settle(&mut fs);
        create(&mut fs, root, "a", &content(1, 1), 5);
        wait(1000);
        let first = fs.lookup_in_dir(root, "a").unwrap().0;
        fs.truncate_file_to(root, "a", 3 << 20).unwrap();
        assert!(fs.is_partly_valid(first));
        if way == 2 { settle(&mut fs); }
        let (inode, _, size, ..) = fs.lookup_in_dir(root, "a").unwrap();
        assert!(fs.begin_copy(root, "a", inode, size).is_none());
        if way == 0 { save_by_rename(&mut fs, root, "a", &content(1, 2), 5); } else { save_in_place(&mut fs, root, "a", &content(1, 2)); }
        assert_eq!(fs.versions.index.len(), 0);
        assert!(!fs.is_partly_valid(first));
        settle(&mut fs);

        // The next content is complete, also in the clusters of the last one.
        wait(1000);
        save_in_place(&mut fs, root, "a", &content(1, 3));
        assert_eq!(versions(&fs, root, "a").unwrap(), [(1, 2)]);
        settle(&mut fs);
        assert_eq!(check_clusters(&fs).unwrap(), 0);
        host_disk::detach(id);
    }
}
