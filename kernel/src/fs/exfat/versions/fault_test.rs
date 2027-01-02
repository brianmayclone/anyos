//! Errors and losses of power at the edges of the store
use super::*;

#[test]
fn the_first_change_after_the_store_was_made() {
    let (mut seen, mut cuts) = (0, Vec::new());
    for seed in 1..30 {
        let id = host_disk::attach(host_disk::format(1000), seed);
        let mut fs = mount(id);
        let root = fs.root_cluster;
        create(&mut fs, root, "a", &content(1, 0), 5);
        fs.link_barrier().unwrap();
        fs.enable_versions().unwrap();
        disk(id).as_mut().unwrap().cut_every = 1;
        fs.keeping(true, |fs| fs.truncate_file(root, "a")).unwrap();
        host_disk::pass(id);
        cuts.extend(std::mem::take(&mut disk(id).as_mut().unwrap().cuts));
        host_disk::detach(id);
    }
    for (_, image) in cuts {
        let id = host_disk::attach(image, 1);
        let fs = mount(id);
        let (inode, _, size, ..) = fs.lookup_in_dir(fs.root_cluster, "a").unwrap();
        if size == 0 {
            assert_eq!(versions(&fs, fs.root_cluster, "a").unwrap(), [(1, 0)]);
            seen += 1;
        } else {
            assert_eq!(which(&read(&fs, inode, size)).unwrap(), (1, 0));
        }
        host_disk::detach(id);
    }
    assert!(seen > 5);
}

#[test]
fn a_record_that_cannot_be_cleared_stays_in_use() {
    let (id, mut fs) = new_volume(1000, 21);
    let root = fs.root_cluster;
    create(&mut fs, root, "a", &content(1, 0), 5);
    save_by_rename(&mut fs, root, "a", &content(1, 1), 5);
    for _ in 0..2 {
        host_disk::pass(id);
        host_disk::flush(id);
        if fs.versions.waiting[0].entered.is_none() { fs.settle_versions(); }
    }
    let live = |fs: &ExFatFs| fs.versions.records.as_ref().unwrap().live().len();
    assert_eq!(live(&fs), 1);
    disk(id).as_mut().unwrap().broken = true;
    fs.settle_versions();
    disk(id).as_mut().unwrap().broken = false;
    assert_eq!(live(&fs), 1, "another record could take its place");
    settle(&mut fs);
    assert_eq!((live(&fs), versions(&fs, root, "a").unwrap()), (0, vec![(1, 0)]));
    host_disk::detach(id);
}

#[test]
fn a_full_disk_does_not_take_a_version_that_waits_for_its_entry() {
    let (id, mut fs) = new_volume(1500, 22);
    let root = fs.root_cluster;
    create(&mut fs, root, "a", &content(1, 0), 5);
    // As many as fit into one cluster of their folder
    for number in 1..33 { wait(100); save_by_rename(&mut fs, root, "a", &content(1, number), 5); settle(&mut fs); }
    while fs.free_clusters > 0 { fs.alloc_cluster().unwrap(); }
    assert_eq!(versions(&fs, root, "a").unwrap().len(), 32);
    wait(100);
    fs.keeping(true, |fs| fs.truncate_file(root, "a")).unwrap();
    for _ in 0..4 { fs.link_barrier().unwrap(); }
    assert_eq!(versions(&fs, root, "a").unwrap().len(), 33);
    drop(fs);
    host_disk::pass(id);
    host_disk::flush(id);
    let image = host_disk::detach(id);
    let id = host_disk::attach(image, 23);
    let fs = mount(id);
    assert_eq!(versions(&fs, root, "a").unwrap().len(), 33, "also after a restart");
    host_disk::detach(id);
}

#[test]
fn a_write_that_cannot_fit_costs_nothing() {
    let (id, mut fs) = new_volume(256, 24);
    let root = fs.root_cluster;
    create(&mut fs, root, "a", &content(3, 0), 5);
    wait(100);
    save_by_rename(&mut fs, root, "a", &content(3, 1), 5);
    settle(&mut fs);
    while fs.free_clusters > 0 { fs.alloc_cluster().unwrap(); }
    let clusters = fs.versions.clusters() as usize;
    assert!(matches!(fs.write_file(0, 0, &vec![1; (clusters + 1) * 4096], 0), Err(FsError::NoSpace)));
    assert_eq!((versions(&fs, root, "a").unwrap(), fs.count_free_clusters()), (vec![(3, 0)], 0));
    // What fits gets the space.
    fs.write_file(0, 0, &vec![1; clusters * 4096], 0).unwrap();
    assert_eq!(fs.count_free_clusters(), 0);
    host_disk::detach(id);
}

#[test]
fn an_open_version_from_the_future_stops_the_thinning() {
    let (id, mut fs) = new_volume(1000, 25);
    let root = fs.root_cluster;
    create(&mut fs, root, "a", &content(1, 0), 5);
    save_by_rename(&mut fs, root, "a", &content(1, 1), 5);
    let saved = NOW.get();
    fs.pin_version((history(&fs, root, "a"), 1));
    assert_eq!(fs.versions.index.latest(), saved);
    host_disk::detach(id);
}

/// Windows can leave old data of others behind what was written.
#[test]
fn no_version_of_a_file_that_is_not_completely_written() {
    let (id, mut fs) = new_volume(1000, 26);
    let root = fs.root_cluster;
    for name in ["a", "b"] {
        create(&mut fs, root, name, &content(1, 0), 5);
        fs.edit_entry(root, name, |set| {
            set[40..48].copy_from_slice(&8u64.to_le_bytes());
            Ok(())
        }).unwrap();
    }
    assert!(!copy(&mut fs, root, "b"));
    save_by_rename(&mut fs, root, "a", &content(1, 1), 5);
    settle(&mut fs);
    assert_eq!((fs.versions.index.len(), check_clusters(&fs).unwrap()), (0, 0));
    host_disk::detach(id);
}

/// Within one edit a deleted backup makes no version. The power fails when its
/// name is gone and its clusters are still in use.
#[test]
fn the_clusters_of_a_backup_are_released_after_a_loss_of_power() {
    let (id, mut fs) = new_volume(1500, 27);
    let root = fs.root_cluster;
    create(&mut fs, root, "a", &content(1, 0), 5);
    wait(100);
    save_with_backup(&mut fs, root, "a", &content(1, 1), 5);
    settle(&mut fs);
    save_with_backup(&mut fs, root, "a", &content(1, 2), 5);
    assert_eq!(fs.versions.waiting.len(), 1);
    host_disk::pass(id);
    host_disk::flush(id);
    drop(fs);
    let id = host_disk::attach(host_disk::detach(id), 28);
    let mut fs = mount(id);
    assert!(fs.place(root, "backup~").is_err());
    settle(&mut fs);
    assert_eq!((versions(&fs, root, "a").unwrap(), check_clusters(&fs).unwrap()), (vec![(1, 0)], 0));
    host_disk::detach(id);
}
