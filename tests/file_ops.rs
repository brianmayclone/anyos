//! cp, mv and rm must not lose a file, whatever leads to it.
//! rustc --edition 2021 --test -O tests/file_ops.rs -o build/file_ops && build/file_ops
extern crate alloc;
pub use alloc::{format, string::String, vec, vec::Vec};

#[allow(dead_code)]
#[path = "../libs/stdlib/src/file_ops.rs"]
mod file_ops;
#[allow(dead_code)]
#[path = "../libs/stdlib/src/path.rs"]
mod path;
#[allow(dead_code)]
#[path = "../libs/stdlib/src/posix.rs"]
mod posix;

mod process {
    pub const ARGS_MAX: usize = 4096;
    pub fn getuid() -> u16 {
        super::fs::with(|disk| disk.uid)
    }
    pub fn getpid() -> u32 {
        7
    }
}

/// The calls of anyOS on a folder of this computer. As there, writing does not
/// follow links, and folders are not entered through them.
mod fs {
    use super::*;
    pub const PATH_MAX: usize = 1023;
    use std::cell::RefCell;
    use std::fs::{self as host, File};
    use std::io::{Read, Write};
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    pub const O_WRITE: u32 = 1;
    pub const O_CREATE: u32 = 4;
    pub const O_TRUNC: u32 = 8;

    #[derive(Default)]
    pub struct Disk {
        pub root: String,
        pub uid: u16,
        /// Owner of all links
        pub links: u16,
        /// Bytes until the disk is full
        pub room: Option<usize>,
        /// No new files in this folder
        pub closed: String,
        /// Something that happens while a folder is copied
        pub meanwhile: Option<fn()>,
        pub overwritten_links: u32,
        pub files: Vec<Option<File>>,
    }

    thread_local!(static DISK: RefCell<Disk> = RefCell::default());
    pub fn with<T>(run: impl FnOnce(&mut Disk) -> T) -> T {
        DISK.with(|disk| run(&mut disk.borrow_mut()))
    }

    pub fn real(path: &str) -> String {
        with(|disk| format!("{}{}", disk.root, path))
    }

    /// For changes: no folder of the path is a link.
    fn direct(path: &str) -> Option<String> {
        let linked = path.match_indices('/').skip(1).any(|(end, _)| host::symlink_metadata(real(&path[..end])).is_ok_and(|m| m.is_symlink()));
        (!linked).then(|| real(path))
    }

    fn code(ok: bool) -> u32 {
        if ok { 0 } else { u32::MAX }
    }

    fn inside(link: &str) -> String {
        host::read_link(link).unwrap().to_str().unwrap().into()
    }

    /// Reading follows links.
    fn followed(path: &str) -> String {
        let mut path = String::from(path);
        'again: loop {
            for end in path.match_indices('/').map(|(end, _)| end).skip(1).chain([path.len()]) {
                if host::symlink_metadata(real(&path[..end])).is_ok_and(|m| m.is_symlink()) {
                    path = path::absolute(&format!("{}{}", inside(&real(&path[..end])), &path[end..]), path::parent(&path[..end]));
                    continue 'again;
                }
            }
            return real(&path);
        }
    }

    fn info(file: std::io::Result<host::Metadata>, buf: &mut [u32; 7]) -> u32 {
        let Ok(m) = file else { return u32::MAX };
        let bits = m.permissions().mode() as u16 & 0o777;
        let mode = if bits == 0o666 || m.is_dir() { 0xFFF } else { posix::encode(bits, false) };
        let uid = with(|disk| if m.is_symlink() { disk.links } else { disk.uid });
        *buf = [m.is_dir() as u32, m.len() as u32, m.is_symlink() as u32, uid as u32, 0, mode as u32, m.mtime() as u32];
        0
    }
    pub fn lstat(path: &str, buf: &mut [u32; 7]) -> u32 {
        // Folders on the way are followed.
        let name = path.rfind('/').unwrap();
        info(host::symlink_metadata(followed(&path[..name]) + &path[name..]), buf)
    }
    pub fn stat(path: &str, buf: &mut [u32; 7]) -> u32 {
        info(host::metadata(followed(path)), buf)
    }
    pub fn getcwd(buf: &mut [u8]) -> u32 {
        buf[0] = b'/';
        1
    }
    pub fn readlink(path: &str, buf: &mut [u8]) -> u32 {
        let target = inside(&real(path));
        buf[..target.len()].copy_from_slice(target.as_bytes());
        target.len() as u32
    }
    pub fn open(path: &str, flags: u32) -> u32 {
        let file = if flags & O_WRITE == 0 {
            File::open(followed(path))
        } else {
            let Some(file) = direct(path) else { return u32::MAX };
            let old = host::symlink_metadata(&file);
            if old.as_ref().is_ok_and(|m| m.is_symlink()) {
                with(|disk| disk.overwritten_links += 1);
                return u32::MAX;
            }
            if old.is_err() && with(|disk| disk.closed == path::parent(path)) {
                return u32::MAX;
            }
            let new = old.is_err();
            let opened = File::options().write(true).create(flags & O_CREATE != 0).truncate(flags & O_TRUNC != 0).open(&file);
            if new && opened.is_ok() {
                host::set_permissions(&file, host::Permissions::from_mode(0o666)).unwrap();
            }
            opened
        };
        let Ok(file) = file else { return u32::MAX };
        with(|disk| {
            disk.files.push(Some(file));
            disk.files.len() as u32 - 1
        })
    }
    pub fn close(file: u32) -> u32 {
        code(with(|disk| disk.files.get_mut(file as usize).and_then(Option::take)).is_some())
    }
    pub fn read(file: u32, buf: &mut [u8]) -> u32 {
        // Not always all at once
        let len = buf.len().min(100_000);
        with(|disk| disk.files[file as usize].as_mut().unwrap().read(&mut buf[..len]).unwrap() as u32)
    }
    pub fn write(file: u32, data: &[u8]) -> u32 {
        with(|disk| {
            let len = data.len().min(disk.room.unwrap_or(usize::MAX));
            if let Some(room) = &mut disk.room {
                *room -= len;
            }
            disk.files[file as usize].as_mut().unwrap().write(&data[..len]).unwrap() as u32
        })
    }
    pub fn rename(old: &str, new: &str) -> u32 {
        let volume = |path: &str| path.starts_with("/usb/");
        let (Some(a), Some(b)) = (direct(old), direct(new)) else { return u32::MAX };
        code(volume(old) == volume(new) && host::rename(a, b).is_ok())
    }
    pub fn unlink(path: &str) -> u32 {
        let Some(file) = direct(path) else { return u32::MAX };
        code(host::remove_file(&file).is_ok() || host::remove_dir(&file).is_ok())
    }
    pub fn remove_tree(path: &str) -> bool {
        let Some(file) = direct(path) else { return false };
        host::remove_file(&file).is_ok() || host::remove_dir_all(&file).is_ok()
    }
    pub fn mkdir(path: &str) -> u32 {
        code(create_folder(path).is_ok())
    }
    pub fn create_folder(path: &str) -> std::io::Result<()> {
        host::create_dir(direct(path).ok_or(std::io::ErrorKind::NotADirectory)?)
    }
    pub fn symlink(target: &str, path: &str) -> u32 {
        code(direct(path).is_some_and(|path| std::os::unix::fs::symlink(target, path).is_ok()))
    }
    pub fn chmod(path: &str, mode: u16) -> u32 {
        let bits = posix::decode(mode).unwrap_or(0o666);
        code(direct(path).is_some_and(|path| host::set_permissions(path, host::Permissions::from_mode(bits as u32)).is_ok()))
    }
    pub fn chown(_: &str, _: u16, _: u16) -> u32 {
        0
    }

    pub struct Entry {
        pub name: String,
    }
    pub fn read_dir(path: &str) -> std::io::Result<std::vec::IntoIter<Entry>> {
        let mut all: Vec<Entry> = host::read_dir(followed(path))?.map(|e| Entry { name: e.unwrap().file_name().into_string().unwrap() }).collect();
        all.sort_by(|a, b| a.name.cmp(&b.name));
        if let Some(run) = with(|disk| disk.meanwhile.take()) {
            run();
        }
        Ok(all.into_iter())
    }
}

use file_ops::{copy, is_system_folder, make_folder, remove, rename, save};
use std::fs as host;

/// Longer than one block
fn text(seed: u8) -> Vec<u8> {
    (0..600_000u32).map(|i| (i.wrapping_mul(31) >> 3) as u8 ^ seed).collect()
}
fn put(path: &str, seed: u8) {
    host::write(fs::real(path), text(seed)).unwrap();
    host::set_permissions(fs::real(path), std::os::unix::fs::PermissionsExt::from_mode(0o666)).unwrap();
}
fn has(path: &str, seed: u8) -> bool {
    host::read(fs::real(path)).is_ok_and(|found| found == text(seed))
}
fn names(path: &str) -> Vec<String> {
    let mut all: Vec<_> = host::read_dir(fs::real(path)).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    all.sort();
    all
}

/// /real with the files a and b, /link leads there. /usb is another volume.
fn start(name: &str) {
    let root = std::env::temp_dir().join(format!("anyos-file-ops-{}-{name}", std::process::id()));
    let _ = host::remove_dir_all(&root);
    fs::with(|disk| *disk = fs::Disk { root: root.to_str().unwrap().into(), uid: 1000, links: 1000, ..Default::default() });
    for folder in ["", "/real", "/usb"] {
        host::create_dir(fs::real(folder)).unwrap();
    }
    put("/real/a", 1);
    put("/real/b", 2);
    assert_eq!(fs::symlink("/real", "/link"), 0);
}
fn end() {
    assert_eq!(fs::with(|disk| disk.overwritten_links), 0);
    host::remove_dir_all(fs::real("")).unwrap();
}

#[test]
fn one_file_by_two_paths_stays() {
    start("paths");
    for (from, to) in [("/link/a", "/real/a"), ("/real/a", "/link/a"), ("/link/a", "/link"), ("/real/a", "/link")] {
        assert!(copy(from, to, false).is_err(), "cp {from} {to}");
        assert!(rename(from, to).is_err(), "mv {from} {to}");
        assert!(has("/real/a", 1), "{from} {to}");
    }
    assert!(copy("/real", "/link/in", true).is_err());
    // Two names of one file
    host::hard_link(fs::real("/real/a"), fs::real("/real/name")).unwrap();
    let _ = copy("/real/a", "/real/name", false);
    assert!(has("/real/a", 1) && has("/real/name", 1));
    // The same where no second file can be made
    host::hard_link(fs::real("/real/b"), fs::real("/real/other")).unwrap();
    fs::with(|disk| disk.closed = "/real".into());
    let _ = copy("/real/b", "/real/other", false);
    assert!(has("/real/b", 2) && has("/real/other", 2));
    copy("/real/a", "/real/b", false).unwrap();
    assert!(has("/real/b", 1));
    end();
}

#[test]
fn links_lead_to_the_file() {
    start("links");
    fs::symlink("b", "/real/to-b");
    fs::symlink("/real/new", "/real/to-new");
    copy("/real/a", "/link/to-b", false).unwrap();
    copy("/link/a", "/real/to-new", false).unwrap();
    assert!(has("/real/b", 1) && has("/real/new", 1));
    assert!(host::symlink_metadata(fs::real("/real/to-b")).unwrap().is_symlink());
    rename("/link/a", "/link/c").unwrap();
    make_folder("/link/x/y", true).unwrap();
    rename("/real/c", "/link/x").unwrap();
    assert!(has("/real/x/c", 1));
    remove("/link/x/c", false).unwrap();
    remove("/link/to-b", false).unwrap();
    assert!(has("/real/b", 1), "only the link goes");
    remove("/link", true).unwrap();
    assert_eq!(names("/real"), ["b", "new", "to-new", "x"]);
    fs::symlink("two", "/one");
    fs::symlink("one", "/two");
    assert!(copy("/real/b", "/one", false).is_err());
    fs::symlink("/", "/all");
    assert!(is_system_folder("/all/System") && !is_system_folder("/all/real/b"));
    end();
}

#[test]
fn links_of_others_are_not_followed_for_writing() {
    start("others");
    fs::with(|disk| disk.links = 1001);
    fs::symlink("/real/b", "/usb/trap");
    assert!(copy("/real/a", "/usb/trap", false).is_err());
    assert!(copy("/real/a", "/link/b", false).is_err());
    assert!(rename("/real/a", "/link/b").is_err());
    assert!(remove("/link/b", false).is_err() && make_folder("/link/x", false).is_err());
    assert!(has("/real/a", 1) && has("/real/b", 2));
    copy("/link/a", "/usb/a", false).unwrap(); // Reading is fine.
    fs::with(|disk| disk.links = 0);
    copy("/real/a", "/link/b", false).unwrap();
    assert!(has("/usb/a", 1) && has("/real/b", 1));
    end();
}

#[test]
fn a_full_disk_costs_nothing() {
    start("full");
    let full = || fs::with(|disk| disk.room = Some(300_000));
    full();
    assert!(copy("/real/a", "/real/b", false).is_err());
    assert!(has("/real/b", 2));
    full();
    assert!(copy("/real/a", "/real/new", false).is_err());
    full();
    assert!(rename("/real", "/usb/real").is_err());
    put("/usb/a", 3);
    full();
    assert!(rename("/real/a", "/usb/a").is_err());
    assert!(has("/usb/a", 3) && has("/real/a", 1) && has("/real/b", 2));
    assert_eq!((names("/real"), names("/usb")), (vec!["a".into(), "b".into()], vec!["a".into()]));
    end();
}

#[test]
fn a_program_that_can_not_save_keeps_the_old_file() {
    start("save");
    let write = |seed: u8| {
        move |path: &str| {
            let file = fs::open(path, fs::O_WRITE | fs::O_CREATE | fs::O_TRUNC);
            let data = text(seed);
            let done = file != u32::MAX && fs::write(file, &data) as usize == data.len();
            fs::close(file);
            if done { Ok(()) } else { Err(()) }
        }
    };
    fs::with(|disk| disk.room = Some(300_000));
    assert!(save("/real/a", write(5)).is_err() && save("/real/new", write(5)).is_err());
    assert!(has("/real/a", 1));
    fs::with(|disk| disk.room = None);
    save("/real/a", write(5)).unwrap();
    save("/real/new", write(6)).unwrap();
    assert!(has("/real/a", 5) && has("/real/new", 6));
    // Where no second file can be made, it is written directly.
    fs::with(|disk| disk.closed = "/real".into());
    save("/real/b", write(7)).unwrap();
    assert!(has("/real/b", 7));
    assert_eq!(names("/real"), ["a", "b", "new"]);
    end();
}

#[test]
fn moving_to_another_volume_removes_only_what_arrived() {
    start("volumes");
    host::set_permissions(fs::real("/real/b"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    fs::with(|disk| disk.meanwhile = Some(|| put("/real/late", 4)));
    assert!(rename("/real", "/usb").is_err());
    assert!(has("/usb/real/a", 1) && has("/usb/real/b", 2));
    assert_eq!(names("/real"), ["late"]);
    assert!(has("/real/late", 4));
    let mode = std::os::unix::fs::PermissionsExt::mode(&host::metadata(fs::real("/usb/real/b")).unwrap().permissions());
    assert_eq!(mode & 0o777, 0o755, "a program stays one");
    rename("/usb/real", "/back").unwrap();
    assert_eq!((names("/back"), names("/usb").len()), (vec!["a".into(), "b".into()], 0));
    end();
}
