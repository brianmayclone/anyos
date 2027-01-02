// SPDX-License-Identifier: MIT
//! Real allocator paths on a small volume with three reclaimable clusters.
use super::*;

fn pressure(left: u32) -> (u8, ExFatFs) {
    let (id, mut fs) = new_volume(256, 91 + u64::from(left));
    let root = fs.root_cluster;
    create(&mut fs, root, "a", &content(3, 0), 5);
    wait(100);
    save_by_rename(&mut fs, root, "a", &content(3, 1), 5);
    settle(&mut fs);
    let fill = (fs.free_clusters - left) as usize * 4096;
    create(&mut fs, root, "fill", &vec![0x55; fill], 5);
    settle(&mut fs);
    assert_eq!(fs.count_free_clusters(), left);
    assert_eq!(versions(&fs, root, "a").unwrap(), [(3, 0)]);
    assert_eq!(fs.fs_stats().1, u64::from(left + 3) * 4096);
    (id, fs)
}

fn verify(id: u8, mut fs: ExFatFs, free: u32, extra: usize) {
    settle(&mut fs);
    fs.finish().unwrap();
    assert!(host_disk::pass(id));
    assert!(host_disk::flush(id));
    let fs = mount(id);
    assert_eq!(check_clusters(&fs).unwrap(), 0);
    assert_eq!(fs.versions.index.len(), 0);
    assert_eq!(fs.count_free_clusters(), free);
    assert_eq!(fs.fs_stats().1, u64::from(free) * 4096);
    assert_eq!(
        fs.free_clusters_shared.load(AtomicOrdering::Relaxed),
        u64::from(free)
    );
    let (inode, _, size, ..) = fs.lookup_in_dir(fs.root_cluster, "a").unwrap();
    let mut expected = content(3, 1);
    expected.resize(expected.len() + extra, 0);
    assert_eq!(read(&fs, inode, size), expected);
    host_disk::detach(id);
}

#[test]
fn single_cluster_when_every_bit_is_taken() {
    let (id, mut fs) = pressure(0);
    let first = fs.alloc_cluster().unwrap();
    assert_eq!(fs.count_free_clusters(), 2);
    fs.free_chain(first, false, 4096).unwrap();
    verify(id, fs, 3, 0);
}

#[test]
fn bulk_allocation_uses_the_advertised_space() {
    let (id, mut fs) = pressure(1);
    let first = fs.alloc_clusters(4).unwrap();
    assert_eq!(fs.count_free_clusters(), 0);
    assert_eq!(fs.fs_stats().1, 0);
    fs.free_chain(first, false, 4 * 4096).unwrap();
    verify(id, fs, 4, 0);
}

#[test]
fn extension_reclaims_before_zero_fill() {
    let (id, mut fs) = pressure(1);
    let root = fs.root_cluster;
    let (inode, _, size, ..) = fs.lookup_in_dir(root, "a").unwrap();
    fs.truncate_open_file_to(root, "a", inode, size, size + 4 * 4096)
        .unwrap();
    verify(id, fs, 0, 4 * 4096);
}

#[test]
fn impossible_request_leaves_history_and_free_space_intact() {
    let (id, mut fs) = pressure(1);
    let root = fs.root_cluster;
    assert!(matches!(fs.alloc_clusters(5), Err(FsError::NoSpace)));
    assert!(matches!(
        fs.truncate_file_to(root, "a", u64::MAX),
        Err(FsError::NoSpace)
    ));
    settle(&mut fs);
    assert_eq!(versions(&fs, root, "a").unwrap(), [(3, 0)]);
    assert_eq!(fs.count_free_clusters(), 1);
    assert_eq!(check_clusters(&fs).unwrap(), 0);
    host_disk::detach(id);
}

#[test]
fn the_store_cannot_reclaim_while_saving_a_version() {
    let (id, mut fs) = pressure(0);
    fs.versions.busy = true;
    assert!(matches!(fs.alloc_cluster(), Err(FsError::NoSpace)));
    assert!(fs.versions.busy);
    fs.versions.busy = false;
    assert_eq!(versions(&fs, fs.root_cluster, "a").unwrap(), [(3, 0)]);
    assert_eq!(check_clusters(&fs).unwrap(), 0);
    host_disk::detach(id);
}

#[test]
fn failed_removal_does_not_make_clusters_available() {
    let (id, mut fs) = pressure(0);
    disk(id).as_mut().unwrap().broken = true;
    assert!(matches!(fs.alloc_cluster(), Err(FsError::IoError)));
    assert!(!fs.versions.busy);
    assert_eq!(fs.count_free_clusters(), 0);
    // The failed write never reached the medium. Mount only the durable data.
    let image = host_disk::detach(id);
    let id = host_disk::attach(image, 121);
    let fs = mount(id);
    assert_eq!(versions(&fs, fs.root_cluster, "a").unwrap(), [(3, 0)]);
    assert_eq!(check_clusters(&fs).unwrap(), 0);
    host_disk::detach(id);
}

#[test]
fn reclaim_before_the_version_has_a_directory_entry() {
    let (id, mut fs) = pressure(0);
    let root = fs.root_cluster;
    wait(100);
    fs.keeping(true, |fs| fs.truncate_file(root, "a")).unwrap();
    assert_eq!(fs.versions.waiting.len(), 1);
    let available = fs.versions.index.clusters() as u32;
    assert!(available > 3);
    use crate::fs::blockcache::order as passes;
    let pass = passes::next(id);
    let first = fs.alloc_clusters(available).unwrap();
    assert_eq!(passes::next(id), pass + 1);
    assert!(passes::durable(id, pass));
    assert!(fs.versions.waiting.is_empty());
    assert_eq!(fs.count_free_clusters(), 0);
    fs.free_chain(first, false, u64::from(available) * 4096)
        .unwrap();
    settle(&mut fs);
    fs.finish().unwrap();
    assert!(host_disk::pass(id));
    assert!(host_disk::flush(id));
    let fs = mount(id);
    assert_eq!(fs.lookup_in_dir(root, "a").unwrap().2, 0);
    assert_eq!(fs.versions.index.len(), 0);
    assert_eq!(check_clusters(&fs).unwrap(), 0);
    host_disk::detach(id);
}

#[test]
fn reserve_skips_busy_stores_and_works_without_new_versions() {
    let (id, mut fs) = pressure(0);
    fs.versions.busy = true;
    assert!(!fs.replenish_version_reserve());
    assert!(fs.versions.busy);
    assert_eq!(versions(&fs, fs.root_cluster, "a").unwrap(), [(3, 0)]);
    assert_eq!(fs.free_clusters, 0);
    assert_eq!(fs.versions_usage().reclaimable, 3 * 4096);
    fs.versions.busy = false;
    // Switched off, those that exist still give way before anybody waits.
    fs.versions.enabled = false;
    assert!(fs.replenish_version_reserve());
    assert!(versions(&fs, fs.root_cluster, "a").unwrap().is_empty());
    host_disk::detach(id);
}

#[test]
fn reserve_waits_for_close_and_regular_writeback() {
    use crate::fs::blockcache::order as passes;
    let (id, mut fs) = pressure(0);
    let version = fs.versions.index.oldest().unwrap();
    fs.pin_version(version);
    fs.version_opened(version);
    fs.replenish_version_reserve();
    assert_eq!(fs.fs_stats().1, 0);
    assert_eq!(fs.free_clusters_shared.load(AtomicOrdering::Relaxed), 0);
    assert_eq!(fs.versions_usage().fixed, 3 * 4096);
    assert_eq!(versions(&fs, fs.root_cluster, "a").unwrap(), [(3, 0)]);

    fs.unpin_versions(&fs.pinned_versions());
    assert_eq!(fs.fs_stats().1, 3 * 4096);
    let pass = passes::next(id);
    let flushes = disk(id).as_ref().unwrap().flushes;
    assert!(fs.replenish_version_reserve());
    assert_eq!(passes::next(id), pass);
    assert_eq!(disk(id).as_ref().unwrap().flushes, flushes);
    assert_eq!(fs.versions.index.len(), 0);
    assert_eq!(fs.count_free_clusters(), 0);
    assert_eq!(fs.fs_stats().1, 3 * 4096);
    assert_eq!(fs.free_clusters_shared.load(AtomicOrdering::Relaxed), 3);

    assert!(host_disk::pass(id));
    assert!(host_disk::flush(id));
    fs.flush_metadata().unwrap();
    assert_eq!(fs.count_free_clusters(), 3);
    verify(id, fs, 3, 0);
}

#[test]
fn reserve_removes_a_limited_number_of_versions_per_step() {
    let (id, mut fs) = new_volume(1000, 122);
    let root = fs.root_cluster;
    create(&mut fs, root, "a", &content(3, 0), 5);
    for number in 1..=66 {
        wait(100);
        save_by_rename(&mut fs, root, "a", &content(3, number), 5);
    }
    settle(&mut fs);
    let fill = fs.free_clusters as usize * 4096;
    create(&mut fs, root, "fill", &vec![0x55; fill], 5);
    settle(&mut fs);
    assert_eq!(fs.count_free_clusters(), 0);
    assert_eq!(fs.versions.index.len(), 66);
    let advertised = fs.fs_stats().1;
    fs.replenish_version_reserve();
    assert_eq!(versions(&fs, root, "a").unwrap(), [(3, 64), (3, 65)]);
    assert_eq!(fs.fs_stats().1, advertised);
    settle(&mut fs);
    fs.replenish_version_reserve();
    settle(&mut fs);
    assert_eq!(fs.versions.index.len(), 0);
    assert_eq!(u64::from(fs.count_free_clusters()) * 4096, advertised);
    assert_eq!(check_clusters(&fs).unwrap(), 0);
    host_disk::detach(id);
}

#[test]
fn reserve_stops_at_target_even_before_the_pass_is_durable() {
    const TARGET: u32 = (64 << 20) / 4096;
    let (id, mut fs) = new_volume(TARGET + 256, 123);
    let root = fs.root_cluster;
    create(&mut fs, root, "a", &content(3, 0), 5);
    for number in 1..=2 {
        wait(100);
        save_by_rename(&mut fs, root, "a", &content(3, number), 5);
    }
    settle(&mut fs);
    fs.replenish_version_reserve();
    assert_eq!(fs.versions.index.len(), 2);

    // The oldest version occupies exactly three clusters.
    let fill = (fs.free_clusters - (TARGET - 3)) as usize * 4096;
    create(&mut fs, root, "fill", &vec![0x55; fill], 5);
    settle(&mut fs);
    assert_eq!(fs.count_free_clusters(), TARGET - 3);
    assert!(fs.replenish_version_reserve());
    assert!(!fs.replenish_version_reserve());
    assert_eq!(fs.free_clusters, TARGET);
    assert_eq!(fs.count_free_clusters(), TARGET - 3);
    assert_eq!(versions(&fs, root, "a").unwrap(), [(3, 1)]);
    settle(&mut fs);
    assert_eq!(fs.count_free_clusters(), TARGET);
    assert_eq!(check_clusters(&fs).unwrap(), 0);
    host_disk::detach(id);
}

/// A single write needs room, and only very small versions can give it.
#[test]
fn many_small_versions_do_not_go_all_at_once() {
    let (id, mut fs) = new_volume(9000, 125);
    let root = fs.root_cluster;
    let folder = fs.create_dir(root, "small").unwrap();
    for file in 0..1500 { create(&mut fs, folder, &format!("f{file}"), &[1; 4096], 5); }
    settle(&mut fs);
    wait(1000);
    for file in 0..1500 {
        save_in_place(&mut fs, folder, &format!("f{file}"), &[2; 4096]);
        if file % 100 == 99 { settle(&mut fs); }
    }
    assert_eq!(fs.versions.index.len(), 1500);
    let fill = fs.free_clusters as usize * 4096;
    create(&mut fs, root, "fill", &vec![0x55; fill], 5);
    settle(&mut fs);
    let left = fs.versions.index.len();
    fs.alloc_cluster().unwrap();
    assert_eq!(fs.versions.index.len(), left - 1024);
    fs.alloc_clusters(1200).unwrap();
    assert!(fs.free_or_versions() < left as u64);
    host_disk::detach(id);
}
