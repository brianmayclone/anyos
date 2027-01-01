//! A loss of power during a rename can leave both names of one file (#2445).
//! Removing one of them must not touch the content of the other.
use super::*;

const OLD: &str = "old";
const NEW: &str = "new-name-that-is-much-longer-than-the-old-one";

#[test]
#[ignore = "#2445 is not fixed here yet"]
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
