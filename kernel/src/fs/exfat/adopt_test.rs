//! Which files get a new owner, in a folder with more than one cluster, and
//! what is on the volume after it is opened again.
use super::links_test::{format, read, store, write, Disk, DISK, MEDIUM};
use super::*;
use crate::kunit::TestContext;
use alloc::format;

const TO: (u16, u16) = (900, 900);

fn run() -> Result<(), String> {
    let fail = |e: FsError| format!("{e:?}");
    format();
    let mut fs = ExFatFs::new(DISK as u32, 0).map_err(fail)?;
    let root = fs.root_cluster;
    let dir = fs.create_dir_with_mode(root, "Program Files", Some(0xF11), Some((0, 0))).map_err(fail)?;
    // name, mode, owner before, owner after
    let mut files = vec![
        (String::from("private"), 0xF00, 0, 900), (String::from("open"), 0xFFF, 0, 0),
        (String::from("of a user"), 0xF11, 1000, 1000), (String::from("excluded"), 0xF11, 0, 0),
        (String::from("linked"), 0xF11, 0, 0),
    ];
    files.extend((0..90).map(|i| (format!("closed {i} {}", "n".repeat(i % 50)), 0xF11, 0, 900)));
    for (name, mode, uid, _) in &files {
        fs.create_file_with_mode(dir, name, Some(*mode), Some((*uid, *uid))).map_err(fail)?;
    }
    fs.move_to_store(dir, "linked").map_err(fail)?;
    fs.create_dir_with_mode(dir, "Folder", Some(0xF11), Some((0, 0))).map_err(fail)?;
    fs.create_symlink(dir, "away", "/System").map_err(fail)?;

    let wanted = |name: &str| name != "excluded";
    let first = fs.adopt("/Program Files", TO, wanted).map_err(fail)?;
    let second = fs.adopt("/Program Files", TO, wanted).map_err(fail)?;
    if first.changed != 92 || first.linked != 1 || first.folders != ["Folder"] || second.changed != 0 {
        return Err(format!("{} changed, {} linked, {:?}, then {}", first.changed, first.linked, first.folders, second.changed));
    }
    if fs.adopt("/Program Files/away", TO, wanted).is_ok() || fs.adopt("/Program Files/open", TO, wanted).is_ok() {
        return Err(String::from("went through something that is no folder"));
    }
    let check = |fs: &ExFatFs, files: &[(String, u16, u16, u16)]| {
        for (name, mode, _, uid) in files {
            let found = fs.get_permissions(&format!("/Program Files/{name}")).or_else(|e| match e {
                FsError::HardLink(id) => fs.object(id).map(|f| (f.uid, f.gid, f.mode)),
                e => Err(e),
            }).map_err(|e| format!("{name}: {e:?}"))?;
            if found != (*uid, *uid, *mode) {
                return Err(format!("{name}: {found:?}"));
            }
        }
        match fs.get_permissions("/Program Files") {
            Ok((0, 0, 0xF11)) => Ok(()),
            other => Err(format!("the folder itself: {other:?}")),
        }
    };
    check(&fs, &files)?;
    // What a program closes itself, also if somebody put something else there
    fs.create_file_with_mode(dir, "closed later", Some(0xFFF), Some((0, 0))).map_err(fail)?;
    fs.protect("/Program Files/closed later", 0, 0xF11, Some(TO)).map_err(fail)?;
    fs.protect("/Program Files/closed later", 900, 0xF00, None).map_err(fail)?;
    files.push((String::from("closed later"), 0xF00, 0, 900));
    let refused = |r: Result<(), FsError>| matches!(r, Err(FsError::PermissionDenied));
    if !refused(fs.protect("/Program Files/away", 0, 0xF00, Some(TO)))
        || !refused(fs.protect("/Program Files/of a user", 0, 0xF00, Some(TO)))
        || !matches!(fs.protect("/Program Files/linked", 0, 0xF00, Some(TO)), Err(FsError::HardLink(_)))
        || fs.protect("/Program Files/away/bin", 0, 0xF00, Some(TO)).is_ok()
    {
        return Err(String::from("changed a link, a file of somebody else or one with several names"));
    }
    check(&fs, &files)?;
    fs.settle_links().map_err(fail)?;
    fs.link_barrier().map_err(fail)?;
    drop(fs);
    store(|| true);
    crate::fs::blockcache::invalidate_disk(DISK);
    check(&ExFatFs::new(DISK as u32, 0).map_err(fail)?, &files)
}

pub(crate) fn test(ctx: &mut TestContext) {
    crate::drivers::storage::blockdev::mark_removable(DISK);
    crate::drivers::storage::register_device_io(DISK, read, write);
    let result = run();
    if let Err(message) = &result {
        crate::serial_println!("    new owners: {}", message);
    }
    ctx.expect_true(result.is_ok(), "only closed files of root get the new owner");
    crate::drivers::storage::unregister_device_io(DISK);
    *MEDIUM.lock() = Disk { stored: Vec::new(), log: Vec::new(), flushes: 0 };
}
