//! A loss of power during a rename can leave both names of one file (#2445).
//! Removing one of them must not touch the content of the other.
use super::*;

const OLD: &str = "old";
const NEW: &str = "new-name-that-is-much-longer-than-the-old-one";

#[test]
fn one_of_two_names_can_go() {
    let (mut both, mut damaged) = (0, [0; 2]);
    for seed in 1..40u64 {
        let id = host_disk::attach(host_disk::format(1000), seed);
        let mut fs = mount(id);
        let root = fs.root_cluster;
        for filler in 0..seed { fs.create_file(root, &format!("filler{filler}")).unwrap(); }
        create(&mut fs, root, OLD, &content(1, 0), 5);
        fs.link_barrier().unwrap();
        host_disk::flush(id);
        disk(id).as_mut().unwrap().cut_every = 1;
        fs.rename_entry(root, OLD, root, NEW).unwrap();
        for _ in 0..3 { host_disk::pass(id); host_disk::flush(id); }
        let cuts = std::mem::take(&mut disk(id).as_mut().unwrap().cuts);
        host_disk::detach(id);
        for (_, image) in cuts {
            for (way, damaged) in damaged.iter_mut().enumerate() {
                let id = host_disk::attach(image.clone(), 1);
                let mut fs = mount(id);
                // A mount that repairs this leaves one name.
                let names = [OLD, NEW].map(|name| fs.place(root, name).is_ok());
                assert!(names[0] || names[1]);
                if names == [true, true] {
                    both += 1;
                    let _ = if way == 0 { fs.delete_file(root, OLD) } else { fs.rename_entry(root, OLD, root, NEW) };
                    for _ in 0..4 { let _ = fs.link_barrier(); }
                    create(&mut fs, root, "other", &content(7, 7), 5);
                }
                let left = if names[1] { NEW } else { OLD };
                let (inode, _, size, ..) = fs.lookup_in_dir(root, left).unwrap();
                *damaged += usize::from(which(&read(&fs, inode, size)) != Ok((1, 0)) || check_clusters(&fs).is_err());
                host_disk::detach(id);
            }
        }
    }
    println!("{both} times both names, damaged by deleting: {}, by renaming: {}", damaged[0], damaged[1]);
    assert_eq!(damaged, [0, 0]);
}

/// The same while it replaces a file with versions. Its name can change case,
/// so that every sector of the entry is different.
#[test]
fn an_interrupted_replacement_keeps_the_history() {
    let (mut cut, mut lost) = (0, Vec::new());
    for seed in 1..40u64 {
        for (way, new) in ["A-REPORT-WITH-A-LONG-NAME-FOR-TWO-SECTORS.TXT", "a-report-with-a-long-name-for-two-sectors.txt"].into_iter().enumerate() {
            let (id, mut fs) = new_volume(1000, seed);
            let root = fs.root_cluster;
            let old = "a-report-with-a-long-name-for-two-sectors.txt";
            for filler in 0..seed { fs.create_file(root, &format!("filler{filler}")).unwrap(); }
            create(&mut fs, root, old, &content(1, 0), 5);
            wait(100);
            save_by_rename(&mut fs, root, old, &content(1, 1), 5);
            wait(100);
            create(&mut fs, root, "new.tmp", &content(1, 2), 5);
            settle(&mut fs);
            host_disk::flush(id);
            disk(id).as_mut().unwrap().cut_every = 1;
            fs.keeping(true, |fs| fs.rename_entry(root, "new.tmp", root, new)).unwrap();
            for _ in 0..3 { host_disk::pass(id); host_disk::flush(id); }
            let cuts = std::mem::take(&mut disk(id).as_mut().unwrap().cuts);
            host_disk::detach(id);
            for (at, (_, image)) in cuts.into_iter().enumerate() {
                cut += 1;
                let id = host_disk::attach(image, 1);
                let mut fs = mount(id);
                fs.enable_versions().unwrap();
                let state = match fs.lookup_in_dir(root, old) {
                    Ok((inode, _, size, ..)) => {
                        let now = which(&read(&fs, inode, size));
                        (now, versions(&fs, root, old), fs.place(root, "new.tmp").is_ok())
                    }
                    Err(e) => (Err(format!("{e:?}")), Ok(Vec::new()), fs.place(root, "new.tmp").is_ok()),
                };
                let whole = state == (Ok((1, 1)), Ok(vec![(1, 0)]), true) || state == (Ok((1, 2)), Ok(vec![(1, 0), (1, 1)]), false);
                if !whole || check_clusters(&fs).is_err() { lost.push((seed, way, at, state)); }
                host_disk::detach(id);
            }
        }
    }
    println!("{cut} interrupted replacements, {} wrong: {:?}", lost.len(), &lost[..lost.len().min(6)]);
    assert!(lost.is_empty());
}
