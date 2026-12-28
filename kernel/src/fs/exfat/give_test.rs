//! Everything of one user in a folder gets another owner, and nothing else.
//! Doing it again after an interruption finishes it.
use super::links_test::{format, read, store, write, Disk, DISK, MEDIUM};
use super::*;
use crate::kunit::TestContext;
use alloc::{collections::BTreeMap, format};

const FROM: u16 = 1000;
const TO: u16 = 59999;

fn change(fs: &mut ExFatFs, dir: u32, name: &str, edit: impl Fn(&mut [u8])) -> Result<(), String> {
    let fail = |e: FsError| format!("{e:?}");
    let mut next = Some(dir);
    while let Some(cluster) = next {
        let mut part = fs.read_dir_part(cluster).map_err(fail)?;
        if let Some(found) = fs.find_entry_in_buf(&part.data, name) {
            let total = 1 + found.secondary_count as usize;
            let set = &mut part.data[found.file_entry_offset..][..total * 32];
            edit(set);
            let checksum = ExFatFs::entry_set_checksum(set, total);
            set[2..4].copy_from_slice(&checksum.to_le_bytes());
            fs.write_dir_part(&part).map_err(fail)?;
            fs.dir_cache_clear_dir(dir);
            return Ok(());
        }
        next = fs.next_cluster(cluster);
    }
    Err(format!("no {name}"))
}

/// Half of a character that needs two
fn damage(fs: &mut ExFatFs, dir: u32) -> Result<(), String> {
    change(fs, dir, "damaged", |set| set[66..68].copy_from_slice(&0xD800u16.to_le_bytes()))
}

fn point_to(fs: &mut ExFatFs, dir: u32, name: &str, cluster: u32) -> Result<(), String> {
    change(fs, dir, name, |set| set[52..56].copy_from_slice(&cluster.to_le_bytes()))
}

fn run() -> Result<(), String> {
    let fail = |e: FsError| format!("{e:?}");
    format();
    let mut fs = ExFatFs::new(DISK as u32, 0).map_err(fail)?;
    let root = fs.root_cluster;
    let home = fs.create_dir_with_mode(root, "home", Some(0xF00), (0, 0)).map_err(fail)?;
    // name, owner before, owner after
    let mut files = vec![
        (String::from("home/of root"), (0, 0), (0, 0)), (String::from("home/of another"), (1001, 1001), (1001, 1001)),
        (String::from("home/other group"), (FROM, 44), (TO, 44)), (String::from("outside"), (FROM, FROM), (FROM, FROM)),
        (String::from("home/twice"), (FROM, FROM), (TO, TO)), (String::from("home/also outside"), (FROM, FROM), (FROM, FROM)),
    ];
    files.extend((0..90).map(|i| (format!("home/file {i} {}", "n".repeat(i % 50)), (FROM, FROM), (TO, TO))));
    for (path, owner, _) in &files {
        let (dir, name) = path.strip_prefix("home/").map_or((root, path.as_str()), |name| (home, name));
        fs.create_file_with_mode(dir, name, Some(0xF11), *owner).map_err(fail)?;
    }
    let inner = fs.create_dir_with_mode(home, "Folder", Some(0xF11), (FROM, FROM)).map_err(fail)?;
    fs.create_file_with_mode(inner, "deep", Some(0xF11), (FROM, FROM)).map_err(fail)?;
    fs.create_symlink(home, "away", "/outside", (FROM, FROM)).map_err(fail)?;
    for (name, dir) in [("twice", inner), ("also outside", root)] {
        fs.move_to_store(home, name).map_err(fail)?;
        fs.add_name(home, name, dir, "second name").map_err(fail)?;
    }
    files.extend(["home/Folder", "home/Folder/deep", "home/Folder/second name", "home/away"].map(|p| (p.into(), (FROM, FROM), (TO, TO))));
    files.push((String::from("second name"), (FROM, FROM), (FROM, FROM)));

    // No path leads into a folder with a damaged name.
    let broken = fs.create_dir_with_mode(home, "damaged", Some(0xF11), (FROM, FROM)).map_err(fail)?;
    fs.create_file_with_mode(broken, "file", Some(0xF11), (FROM, FROM)).map_err(fail)?;
    damage(&mut fs, home)?;
    if fs.lookup("/home/damaged").is_ok() {
        return Err(String::from("the name is not damaged"));
    }
    // It contains itself.
    fs.create_dir_with_mode(broken, "loop", Some(0xF11), (FROM, FROM)).map_err(fail)?;
    point_to(&mut fs, broken, "loop", broken)?;
    fs.create_dir_with_mode(home, "deleted meanwhile", Some(0xF11), (FROM, FROM)).map_err(fail)?;

    // Interrupted after the first folder
    let mut names = BTreeMap::new();
    fs.give("/home").map_err(fail)?;
    if fs.give_next(FROM, TO, &mut names).map_err(fail)? != Some(95) {
        return Err(String::from("the first folder"));
    }
    fs.delete_file(home, "deleted meanwhile").map_err(fail)?;
    let mut rest = 0;
    while let Some(changed) = fs.give_next(FROM, TO, &mut names).map_err(fail)? {
        rest += changed;
    }
    // "deep", "file" and "loop"
    names.clear();
    fs.give("/home").map_err(fail)?;
    let mut again = 0;
    while let Some(changed) = fs.give_next(FROM, TO, &mut names).map_err(fail)? {
        again += changed;
    }
    if (rest, again) != (3, 0) {
        return Err(format!("then {rest} and {again} changed"));
    }
    match fs.find_entry_in_buf(&fs.read_dir_raw(broken).map_err(fail)?, "file") {
        Some(file) if (file.uid, file.gid) == (TO, TO) => {}
        _ => return Err(String::from("the file in the damaged folder")),
    }
    let names: Vec<_> = names.into_iter().collect();
    for expected in [(1, 1), (0, 1)] {
        let objects = fs.give_objects(FROM, TO, &names).map_err(fail)?;
        if objects != expected {
            return Err(format!("files with several names: {objects:?}"));
        }
    }
    if fs.give("/home/away").is_ok() {
        return Err(String::from("went through a link"));
    }
    let check = |fs: &ExFatFs| {
        for (path, _, owner) in &files {
            let found = fs.get_permissions(&format!("/{path}")).map(|f| (f.0, f.1)).or_else(|e| match e {
                FsError::HardLink(id) => fs.object(id).map(|f| (f.uid, f.gid)),
                e => Err(e),
            }).map_err(|e| format!("{path}: {e:?}"))?;
            if found != *owner {
                return Err(format!("{path}: {found:?}"));
            }
        }
        Ok(())
    };
    check(&fs)?;
    fs.settle_links().map_err(fail)?;
    fs.link_barrier().map_err(fail)?;
    drop(fs);
    store(|| true);
    crate::fs::blockcache::invalidate_disk(DISK);
    check(&ExFatFs::new(DISK as u32, 0).map_err(fail)?)
}

pub(crate) fn test(ctx: &mut TestContext) {
    crate::drivers::storage::blockdev::mark_removable(DISK);
    crate::drivers::storage::register_device_io(DISK, read, write);
    let result = run();
    if let Err(message) = &result {
        crate::serial_println!("    another user: {}", message);
    }
    ctx.expect_true(result.is_ok(), "everything of the user and nothing else");
    crate::drivers::storage::unregister_device_io(DISK);
    *MEDIUM.lock() = Disk { stored: Vec::new(), log: Vec::new(), flushes: 0 };
}
