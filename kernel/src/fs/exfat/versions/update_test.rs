//! Copies of replaced system files
use super::*;

const GROUP: u32 = 0x2f;

fn kept(fs: &ExFatFs, index: u32) -> Option<(u32, u32)> {
    let path = kept_path(GROUP, index);
    let mut folder = fs.root_cluster;
    let (parents, name) = path[1..].rsplit_once('/').unwrap();
    for part in parents.split('/') { folder = fs.child_dir(folder, part).unwrap()?; }
    let (inode, _, size, ..) = fs.lookup_in_dir(folder, name).ok()?;
    Some(which(&read(fs, inode, size)).unwrap())
}

fn drop_all(fs: &mut ExFatFs) {
    for index in fs.kept_files(GROUP).unwrap() {
        let folder = fs.update_folder(GROUP).unwrap().unwrap().0;
        fs.delete_file(folder, &format!("{index:08x}")).unwrap();
    }
    fs.drop_group(GROUP).unwrap();
}

fn now(fs: &ExFatFs, name: &str) -> Option<(u32, u32)> {
    let (inode, _, size, ..) = fs.lookup_in_dir(fs.root_cluster, name).ok()?;
    Some(which(&read(fs, inode, size)).unwrap())
}

#[test]
fn replaced_files_wait_for_the_end_of_the_update() {
    // Also on a volume without versions
    let id = host_disk::attach(host_disk::format(1000), 41);
    let mut fs = mount(id);
    let root = fs.root_cluster;
    create(&mut fs, root, "a", &content(1, 0), 0);
    create(&mut fs, root, "b", &content(2, 0), 0);
    assert!(matches!(fs.keep_file(root, "missing", GROUP, 0), Err(FsError::NotFound)));
    assert!(matches!(fs.put_back(root, "a", GROUP, 0), Err(FsError::NotFound)));
    for (index, name) in [(0, "a"), (1, "b")] {
        for _ in 0..2 { fs.keep_file(root, name, GROUP, index).unwrap(); }
    }
    create(&mut fs, root, "a", &content(1, 1), 0);
    assert!(matches!(fs.keep_file(root, "a", GROUP, 1), Err(FsError::AlreadyExists)));
    assert_eq!((kept(&fs, 0), kept(&fs, 1), now(&fs, "a")), (Some((1, 0)), Some((2, 0)), Some((1, 1))));
    assert!(fs.versions_usage().fixed >= 2 * 4096 && fs.versions_usage().reclaimable == 0);
    assert_eq!(fs.fs_stats().1, u64::from(fs.free_clusters) * 4096);
    // Back over the new one, and to a name that is free
    for (index, name) in [(0, "a"), (1, "b")] {
        fs.put_back(root, name, GROUP, index).unwrap();
        assert!(matches!(fs.put_back(root, name, GROUP, index), Err(FsError::NotFound)));
    }
    assert_eq!((now(&fs, "a"), now(&fs, "b")), (Some((1, 0)), Some((2, 0))));
    fs.keep_file(root, "a", GROUP, 0).unwrap();
    for _ in 0..2 { drop_all(&mut fs); }
    settle(&mut fs);
    assert_eq!((now(&fs, "a"), fs.update_folder(GROUP).unwrap(), check_clusters(&fs).unwrap()), (None, None, 0));
    host_disk::detach(id);
}

/// The folder of a full disk that reclaims every version keeps its files.
#[test]
fn a_full_disk_does_not_take_them() {
    let (id, mut fs) = new_volume(600, 42);
    let root = fs.root_cluster;
    create(&mut fs, root, "system", &content(3, 0), 0);
    fs.keep_file(root, "system", GROUP, 7).unwrap();
    create(&mut fs, root, "a", &content(1, 0), 5);
    save_by_rename(&mut fs, root, "a", &content(1, 1), 5);
    settle(&mut fs);
    while fs.alloc_cluster().is_ok() {}
    assert_eq!((versions(&fs, root, "a").unwrap().len(), kept(&fs, 7)), (0, Some((3, 0))));
    host_disk::detach(id);
}

/// The power fails at any write. Then the steps are repeated, as the journal
/// does, and either finish or take everything back.
#[test]
fn an_update_can_be_repeated_after_a_loss_of_power() {
    let mut count = 0;
    for seed in 1..25u64 {
        let (id, mut fs) = new_volume(1500, seed);
        let root = fs.root_cluster;
        for filler in 0..seed % 40 { fs.create_file(root, &format!("filler{filler}")).unwrap(); }
        let names = ["a", "b", "c"];
        for (file, name) in (0..).zip(names) { create(&mut fs, root, name, &content(file, 0), 0); }
        for (file, name) in (0..).zip(names) { create(&mut fs, root, &format!("{name}.new"), &content(file, 1), 0); }
        settle(&mut fs);
        disk(id).as_mut().unwrap().cut_every = 1;
        for (index, name) in (0..).zip(names) {
            fs.keep_file(root, name, GROUP, index).unwrap();
            fs.rename_to_free(root, &format!("{name}.new"), root, name).unwrap();
            if seed % 2 == 0 { host_disk::pass(id); }
        }
        drop(fs);
        let cuts = std::mem::take(&mut disk(id).as_mut().unwrap().cuts);
        host_disk::detach(id);
        for (at, (_, image)) in cuts.into_iter().enumerate() {
            for finish in [true, false] {
                let context = format!("seed {seed}, cut {at}, finish {finish}");
                let id = host_disk::attach(image.clone(), at as u64 + 1);
                let mut fs = mount(id);
                for (index, name) in (0..).zip(names) {
                    let new = format!("{name}.new");
                    if finish {
                        if kept(&fs, index).is_none() || now(&fs, name) == Some((index, 0)) {
                            fs.keep_file(root, name, GROUP, index).unwrap_or_else(|e| panic!("{context}: {name}: {e:?}"));
                        }
                        if now(&fs, &new).is_some() { fs.rename_to_free(root, &new, root, name).unwrap(); }
                    } else {
                        // The new file can have both names as well.
                        if now(&fs, &new).is_some() && now(&fs, name) == Some((index, 1)) {
                            fs.rename_to_free(root, &new, root, name).unwrap();
                        }
                        match fs.put_back(root, name, GROUP, index) {
                            Ok(()) | Err(FsError::NotFound) => {}
                            Err(e) => panic!("{context}: {name}: {e:?}"),
                        }
                        if now(&fs, &new).is_some() { fs.delete_file(root, &new).unwrap(); }
                    }
                }
                if finish { drop_all(&mut fs); }
                settle(&mut fs);
                create(&mut fs, root, "other", &content(9, 9), 0);
                for (file, name) in (0..).zip(names) {
                    assert_eq!(now(&fs, name), Some((file, u32::from(finish))), "{context}: {name}");
                }
                check_clusters(&fs).unwrap_or_else(|e| panic!("{context}: {e}"));
                host_disk::detach(id);
                count += 1;
            }
        }
    }
    println!("{count} interrupted updates");
    assert!(count > 500);
}

/// Files without clusters, and files with several names
#[test]
fn empty_and_linked_files_can_be_repeated_as_well() {
    let (mut count, mut both) = (0, 0);
    for seed in 1..20u64 {
        for linked in [false, true] {
            let (id, mut fs) = new_volume(1500, seed);
            let root = fs.root_cluster;
            for filler in 0..seed { fs.create_file(root, &format!("filler{filler}")).unwrap(); }
            if linked {
                create(&mut fs, root, "a", &content(1, 0), 0);
                fs.move_to_store(root, "a").unwrap();
                fs.add_name(root, "a", root, "second").unwrap();
            } else {
                fs.create_file(root, "a").unwrap();
            }
            settle(&mut fs);
            disk(id).as_mut().unwrap().cut_every = 1;
            assert!(fs.keep_file(root, "a", GROUP, 0).unwrap());
            assert!(!fs.keep_file(root, "a", GROUP, 0).unwrap());
            drop(fs);
            let cuts = std::mem::take(&mut disk(id).as_mut().unwrap().cuts);
            host_disk::detach(id);
            for (at, (_, image)) in cuts.into_iter().enumerate() {
                for back in [false, true] {
                    let context = format!("seed {seed}, linked {linked}, cut {at}, back {back}");
                    let id = host_disk::attach(image.clone(), at as u64 + 1);
                    let mut fs = mount(id);
                    let there = |fs: &ExFatFs| fs.update_folder(GROUP).unwrap().is_some_and(|(folder, _)| fs.place(folder, "00000000").is_ok());
                    both += usize::from(there(&fs) && fs.place(root, "a").is_ok());
                    if back {
                        match fs.put_back(root, "a", GROUP, 0) {
                            Ok(()) | Err(FsError::NotFound) => {}
                            Err(e) => panic!("{context}: {e:?}"),
                        }
                    } else {
                        fs.keep_file(root, "a", GROUP, 0).unwrap_or_else(|e| panic!("{context}: {e:?}"));
                    }
                    assert_eq!((there(&fs), fs.place(root, "a").is_ok()), (!back, back), "{context}");
                    if !back {
                        // Another file is still refused.
                        create(&mut fs, root, "a", &content(2, 0), 0);
                        assert!(matches!(fs.keep_file(root, "a", GROUP, 0), Err(FsError::AlreadyExists)), "{context}");
                    }
                    settle(&mut fs);
                    if linked {
                        let Err(FsError::HardLink(object)) = fs.lookup_in_dir(root, "second") else { panic!("{context}") };
                        let object = fs.object(object).unwrap();
                        assert_eq!(which(&read(&fs, object.first_cluster, object.data_length)).unwrap(), (1, 0), "{context}");
                    }
                    host_disk::detach(id);
                    count += 1;
                }
            }
        }
    }
    assert!(count > 200 && both > 20, "{count} {both}");
}

/// Everything visible is equal, but each has its own versions.
#[test]
fn empty_files_with_different_histories_are_two_files() {
    let (id, mut fs) = new_volume(1000, 43);
    let root = fs.root_cluster;
    for (name, history) in [("a", 1), ("b", 2)] {
        fs.create_file(root, name).unwrap();
        fs.edit_entry(root, name, |set| {
            set_mark(set, (HISTORY | history, 1));
            Ok(())
        }).unwrap();
    }
    fs.keep_file(root, "a", GROUP, 0).unwrap();
    assert!(matches!(fs.keep_file(root, "b", GROUP, 0), Err(FsError::AlreadyExists)));
    assert_eq!(history(&fs, root, "b"), HISTORY | 2);
    let (folder, _) = fs.update_folder(GROUP).unwrap().unwrap();
    assert_eq!(history(&fs, folder, "00000000"), HISTORY | 1);
    host_disk::detach(id);
}
