//! A change through a link reaches the file behind it, and never the link.
use super::*;
use super::extent_test::{on_test_volume, MOUNT};
use crate::kunit::TestContext;
use crate::task::scheduler;
use alloc::format;

const OTHER: u16 = 41;
const CALLER: u16 = 42;
const WRITE: FileFlags = FileFlags { write: true, truncate: true, ..FileFlags::READ_ONLY };
const CREATE: FileFlags = FileFlags { create: true, ..WRITE };

fn at(name: &str) -> String {
    format!("{MOUNT}/{name}")
}

/// What the native calls do with a path
fn save(name: &str, text: &[u8], flags: FileFlags) -> Result<(), FsError> {
    let fd = open_posix(&follow::target(&at(name))?, flags, None)?;
    write_back(fd, text)?;
    close(fd)
}

fn has(name: &str, text: &[u8]) -> bool {
    read_file_to_vec(&at(name)).is_ok_and(|found| found == text)
}

fn is_link(name: &str) -> bool {
    lstat(&at(name)).is_ok_and(|st| st.is_symlink)
}

fn missing(name: &str) -> bool {
    matches!(lstat(&at(name)), Err(FsError::NotFound))
}

fn refused<T>(result: Result<T, FsError>) -> bool {
    matches!(result, Err(FsError::PermissionDenied))
}

/// Links in the folders of LXE, WXE, AXE and MXE, with the volume as system disk
fn areas() -> Result<bool, FsError> {
    let mut folder = String::new();
    for part in ["System", "var", "lxe", "rootfs", "usr"] {
        folder = folder + "/" + part;
        mkdir(&at(&folder[1..]))?;
    }
    for name in ["System/var/wxe", "System/var/axe", "System/mxe", "home"] {
        mkdir(&at(name))?;
    }
    save("home/a", b"a", CREATE)?;
    save("System/var/lxe/db", b"db", CREATE)?;
    let leads = |link: &str| follow::target_on_system(MOUNT, link);
    // From LXE's own folder into the root of Linux, and from there out again
    create_symlink(&at("System/var/lxe/rootfs/out"), "..")?;
    create_symlink(&at("System/var/lxe/rootfs/lib"), "usr")?;
    create_symlink(&at("System/var/lxe/chain"), "rootfs/out/db")?;
    create_symlink(&at("System/var/lxe/inside"), "rootfs/lib/new")?;
    create_symlink(&at("home/linux"), "/System/var/lxe/rootfs/usr/new")?;
    let linux = refused(leads("/System/var/lxe/chain")) && refused(leads("/System/var/lxe/rootfs/out/db"))
        && leads("/System/var/lxe/inside")?.as_deref() == Some("/System/var/lxe/rootfs/usr/new")
        && leads("/home/linux")?.as_deref() == Some("/System/var/lxe/rootfs/usr/new");
    for area in ["System/var/wxe", "System/var/axe", "System/mxe"] {
        create_symlink(&at(&format!("{area}/out")), "/home/a")?;
        create_symlink(&at(&format!("{area}/in")), "new")?;
        let inside = leads(&format!("/{area}/in"))?;
        if !refused(leads(&format!("/{area}/out"))) || inside != Some(format!("/{area}/new")) {
            return Ok(false);
        }
    }
    for (link, to) in [("home/dev", "/dev/null"), ("home/proc", "/proc/1/mem"), ("home/disk", "/Volumes/x/a")] {
        create_symlink(&at(link), to)?;
        if !refused(leads(&format!("/{link}"))) {
            return Ok(false);
        }
    }
    Ok(linux)
}

/// A program is loaded and named by a path without links
fn programs() -> Result<bool, FsError> {
    use crate::task::app_id::{of_loaded, of_place, real_path};
    let led = [("folder/a", "real/a"), ("file", "real/a"), ("deep/../b", "real/b"), ("new", "real/new"), ("real/none", "real/none")];
    // The first one starts with a step back in the path itself, which counts before the links.
    let led = led.iter().all(|(link, file)| real_path(&at(link)) == if *link == "deep/../b" { at("b") } else { at(file) })
        && real_path(&at("back")) == at("real/b") && real_path(&at("up")) == at("real/b") && real_path(&at("absolute")) == at("real/b") && real_path("/") == "/";
    // Somebody puts a link in the place of the program that was just loaded.
    create_symlink(&at("late"), "real/a")?;
    let named = of_place(&at("late")) == of_loaded(&at("real/a")) && of_loaded(&at("late")) != of_loaded(&at("real/a"));
    Ok(led && named && of_loaded(&at("REAL/A")) == of_loaded(&at("real/a")))
}

fn run() -> Result<[bool; 15], FsError> {
    for folder in ["real", "real/sub", "other", "closed"] {
        mkdir(&at(folder))?;
    }
    for file in ["real/a", "real/b", "real/sub/c", "closed/d"] {
        save(file, b"old", CREATE)?;
    }
    for (link, to) in [
        ("folder", "real"), ("deep", "folder/sub"), ("file", "folder/a"), ("absolute", "/real/b"), ("back", "deep/../b"),
        ("new", "real/new"), ("nowhere", "none/new"), ("one", "two"), ("two", "one"), ("up", "../../../real/b"),
        ("shut", "closed/d"), ("shut-new", "closed/new"),
    ] {
        create_symlink(&at(link), to)?;
    }

    save("file", b"through a link", WRITE)?;
    let file = has("real/a", b"through a link") && is_link("file");
    save("back", b"back", WRITE)?;
    let steps = has("real/b", b"back") && follow::target(&at("up"))? == at("real/b") && follow::target(&at("absolute"))? == at("real/b");
    truncate(&follow::target(&at("absolute"))?)?;
    let emptied = has("real/b", b"") && is_link("absolute");
    save("new", b"new", CREATE)?;
    let created = has("real/new", b"new") && is_link("new")
        && matches!(save("nowhere", b"x", CREATE), Err(FsError::NotFound | FsError::NotADirectory)) && is_link("nowhere");
    let loops = matches!(follow::target(&at("one")), Err(FsError::IoError)) && follow::name(&at("one"))? == at("one");

    let programs = programs()?;
    mkdir(&follow::name(&at("folder/made"))?)?;
    save("deep/e", b"e", CREATE)?;
    rename(&follow::name(&at("deep/e"))?, &follow::name(&at("folder/made/e"))?)?;
    create_symlink(&follow::name(&at("folder/made/l"))?, "e")?;
    delete(&follow::name(&at("deep/c"))?)?;
    let names = has("real/made/e", b"e") && is_link("real/made/l") && missing("real/sub/c") && missing("real/sub/e");
    let exists = matches!(mkdir(&follow::name(&at("folder"))?), Err(FsError::AlreadyExists));
    delete(&follow::name(&at("folder/made/l"))?)?;
    let only_link = missing("real/made/l") && has("real/made/e", b"e");

    // A link that somebody puts there after the path was resolved
    let late = [
        refused(open_posix(&at("file"), WRITE, None)), refused(open_posix(&at("file"), FileFlags { truncate: false, ..WRITE }, None)),
        refused(open_posix(&at("new"), CREATE, None)), refused(truncate(&at("file"))),
        open_posix(&at("folder/x"), CREATE, None).is_err(), truncate(&at("folder/a")).is_err(),
        create_symlink(&at("folder/x"), "a").is_err(), mkdir(&at("folder/x")).is_err(), delete(&at("folder/a")).is_err(),
    ];
    let late = late.iter().all(|right| *right) && has("real/a", b"through a link") && is_link("file") && missing("real/x");

    set_owner(&at("closed"), OTHER, OTHER)?;
    set_mode(&at("closed"), 0xF00)?;
    create_symlink(&at("trap"), "real/a")?;
    set_owner(&at("trap"), OTHER, OTHER)?;
    create_symlink(&at("own"), "real/a")?;
    set_owner(&at("own"), CALLER, CALLER)?;
    let root = refused(follow::target(&at("trap"))) && refused(follow::target(&at("own"))) && follow::name(&at("trap"))? == at("trap");
    let tid = scheduler::current_tid();
    scheduler::set_thread_identity(tid, CALLER, CALLER);
    let owners = refused(follow::target(&at("trap"))) && follow::target(&at("own")).is_ok_and(|path| path == at("real/a"))
        && follow::target(&at("file")).is_ok_and(|path| path == at("real/a"));
    let rights = refused(save("shut", b"x", WRITE)) && refused(save("shut-new", b"x", CREATE));
    scheduler::set_thread_identity(tid, 0, 0);
    let rights = rights && has("closed/d", b"old") && missing("closed/new");
    // There is no system disk here, so its rule is asked directly.
    let shown = links::stores_owners(Some("")) && !links::stores_owners(Some(MOUNT)) && !links::stores_owners(None)
        && shown_owner(&at("real/a"), 0, CALLER) == CALLER && shown_owner(&at("real/a"), 0, 0) == 0
        && shown_owner(&at("real/a"), OTHER, CALLER) == OTHER;
    Ok([file, steps, emptied, created, loops, names && exists, only_link, late, root, owners, rights, follow::areas(), areas()?, shown, programs])
}

pub(crate) fn test(ctx: &mut TestContext) {
    let names = [
        "the file behind a link is written, the link stays",
        "steps back count from where a link led",
        "the file behind a link is emptied",
        "a new file is created where a link leads",
        "links in a circle end",
        "names are created, moved and removed in linked folders",
        "only the link is removed",
        "a link that appears after the check is refused",
        "root follows no links of others",
        "users follow their own links and those of root",
        "the rights of the real folder count",
        "links stay in the area of their programs",
        "no chain of links leads out of an area",
        "the caller stands in for root only where no owner is stored",
        "a program is named by the file that was loaded",
    ];
    match on_test_volume(run) {
        Some(Ok(checks)) => for (ok, name) in checks.into_iter().zip(names) { ctx.expect_true(ok, name); },
        Some(Err(e)) => {
            crate::serial_println!("    {e:?}");
            ctx.expect_true(false, "files for the test");
        }
        None => ctx.expect_true(false, "volume for the test"),
    }
}
