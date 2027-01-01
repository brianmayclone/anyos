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
