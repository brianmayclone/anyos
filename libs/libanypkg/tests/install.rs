//! cargo +stable test --release --features host --target x86_64-unknown-linux-gnu
//! Installs into a temporary folder: the whole application or nothing.
#![allow(dead_code)]
extern crate alloc;
extern crate self as anyos_std;
use libanypkg::{build::{self, Content}, publishers::{Computer, List}, *};
#[path = "../src/install.rs"]
mod install;

pub mod process {
    pub fn getpid() -> u32 { 7 }
}
/// The calls of anyOS on the folder of the test
pub mod fs {
    use std::{cell::RefCell, collections::BTreeMap, fs as host, io::{Read, Seek, SeekFrom, Write}, os::unix::fs::PermissionsExt};
    pub const O_WRITE: u32 = 1;
    pub const O_CREATE: u32 = 4;
    pub const O_TRUNC: u32 = 8;
    pub const SEEK_SET: u32 = 0;
    pub const SEEK_END: u32 = 2;
    thread_local! {
        static OPEN: RefCell<(u32, BTreeMap<u32, host::File>)> = RefCell::default();
        /// The change to the disk that fails, counted down. All later ones fail
        /// as well if the second value is set, as after a power failure.
        pub static BREAK: RefCell<(Option<u32>, bool)> = RefCell::default();
        pub static FREE: RefCell<u64> = const { RefCell::new(u64::MAX) };
        /// One bit of the next written file is wrong on the disk.
        pub static ROT: RefCell<bool> = RefCell::default();
    }
    fn broken() -> bool {
        BREAK.with_borrow_mut(|(n, stays)| match n {
            Some(0) => { if !*stays { *n = None } true }
            Some(n) => { *n -= 1; false }
            None => false,
        })
    }
    fn code(ok: bool) -> u32 { if ok { 0 } else { u32::MAX } }
    fn change(run: impl FnOnce() -> std::io::Result<()>) -> u32 { code(!broken() && run().is_ok()) }
    pub fn mkdir(p: &str) -> u32 { change(|| host::create_dir(p)) }
    pub fn rename(a: &str, b: &str) -> u32 { change(|| host::rename(a, b)) }
    pub fn remove_tree(p: &str) -> bool { change(|| host::remove_dir_all(p)) == 0 }
    pub fn chmod(p: &str, mode: u16) -> u32 {
        assert_eq!(mode, 0xF311);
        change(|| host::set_permissions(p, host::Permissions::from_mode(0o755)))
    }
    pub fn write_bytes(p: &str, d: &[u8]) -> Result<(), ()> { if change(|| host::write(p, d)) == 0 { Ok(()) } else { Err(()) } }
    pub fn lstat(p: &str, _: &mut [u32; 7]) -> u32 { code(host::symlink_metadata(p).is_ok()) }
    pub fn read_to_string(p: &str) -> Result<String, ()> { host::read_to_string(p).map_err(|_| ()) }
    pub fn read_to_vec(p: &str) -> Result<Vec<u8>, ()> { host::read(p).map_err(|_| ()) }
    pub fn open(p: &str, flags: u32) -> u32 {
        let writes = flags & O_WRITE != 0;
        if writes && broken() { return u32::MAX }
        let file = host::OpenOptions::new().read(!writes).write(writes).create(flags & O_CREATE != 0).truncate(flags & O_TRUNC != 0).open(p);
        let Ok(file) = file else { return u32::MAX };
        OPEN.with_borrow_mut(|(n, all)| { *n += 1; all.insert(*n, file); *n })
    }
    fn with<T>(fd: u32, run: impl FnOnce(&mut host::File) -> T) -> T { OPEN.with_borrow_mut(|(_, all)| run(all.get_mut(&fd).unwrap())) }
    pub fn open_files() -> usize { OPEN.with_borrow(|(_, all)| all.len()) }
    pub fn close(fd: u32) -> u32 { code(OPEN.with_borrow_mut(|(_, all)| all.remove(&fd)).is_some()) }
    pub fn read(fd: u32, b: &mut [u8]) -> u32 { with(fd, |f| f.read(b).map_or(u32::MAX, |n| n as u32)) }
    /// Never more than 64 KiB at once, as a full disk or a pipe may do
    pub fn write(fd: u32, b: &[u8]) -> u32 {
        if broken() { return u32::MAX }
        let mut b = b[..b.len().min(65536)].to_vec();
        if ROT.take() { b[0] ^= 1 }
        with(fd, |f| f.write(&b).map_or(u32::MAX, |n| n as u32))
    }
    pub fn lseek64(fd: u32, at: i64, from: u32) -> Option<u64> {
        with(fd, |f| f.seek(if from == SEEK_END { SeekFrom::End(at) } else { SeekFrom::Start(at as u64) }).ok())
    }
    pub fn fsync(_: i32) -> bool { !broken() }
    pub fn sync() {}
    pub struct StatFs { pub free_bytes: u64 }
    pub fn statfs(_: &str) -> Option<StatFs> { Some(StatFs { free_bytes: FREE.with_borrow(|n| *n) }) }
    pub struct Found { pub name: String }
    pub fn read_dir(p: &str) -> Result<Vec<Found>, ()> {
        Ok(host::read_dir(p).map_err(|_| ())?.flatten().map(|e| Found { name: e.file_name().into_string().unwrap() }).collect())
    }
}

const HERE: Computer = Computer { system: "0.5.5800", arch: "x86_64" };
fn package(name: &str, version: &str, id: &str, info_id: &str) -> Vec<u8> {
    let mut c = Content::default();
    let info = format!("id={info_id}\nname={name}\nexec=Paint\nversion={version}\ncapabilities=display\n");
    c.file("Info.conf", info.as_bytes(), false);
    c.file("Paint", version.repeat(50_000).as_bytes(), true);
    c.folder("Data");
    c.file("Data/empty", b"", false);
    let s = String::from;
    let m = Manifest {
        id: s(id), name: s(name), version: s(version), publisher: s("Example"), arch: s("x86_64"),
        system: s("0.5"), rights: vec![s("display")], items: vec![],
    };
    build::package(m, c, &[2; 32]).unwrap()
}
fn paint(version: &str) -> Vec<u8> {
    package("Paint", version, "org.example.paint", "org.example.paint")
}

struct Place(String);
impl Place {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("anypkg-{}-{name}", std::process::id()));
        std::fs::create_dir_all(path.join("apps")).unwrap();
        Self(path.to_str().unwrap().into())
    }
    fn apps(&self) -> String { format!("{}/apps", self.0) }
    fn check(&self, file: &[u8]) -> Result<install::Ready> {
        let path = format!("{}/p.anypkg", self.0);
        std::fs::write(&path, file).unwrap();
        let key = manifest::hex(&libtls::crypto::ed25519::public_key(&[2; 32]));
        let text = format!("anypkg-publishers 1\nserial 1\npublisher {key} org.example.* - Example\n");
        let root = libtls::crypto::ed25519::public_key(&[1; 32]);
        let list = List::open(&build::publishers(&text, &[1; 32]).unwrap(), &[root]).unwrap();
        install::check(&path, &self.apps(), &list, &HERE, &mut |_| true)
    }
    fn install(&self, file: &[u8]) -> Result<String> { self.check(file)?.install(&mut |_| true) }
    /// Folders with the version of what is in them
    fn state(&self) -> Vec<String> {
        let mut all: Vec<_> = std::fs::read_dir(self.apps()).unwrap().flatten().map(|e| {
            let version = install::package_of(e.path().to_str().unwrap()).map_or("?".into(), |p| p.manifest.version);
            format!("{} {version}", e.file_name().to_str().unwrap())
        }).collect();
        all.sort();
        all
    }
}
impl Drop for Place {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

#[test]
fn installs_updates_and_removes() {
    use std::os::unix::fs::PermissionsExt;
    let p = Place::new("fine");
    let ready = p.check(&paint("1.0")).unwrap();
    assert!(ready.installed.is_none() && p.state().is_empty());
    let app = ready.install(&mut |_| true).unwrap();
    drop(ready);
    assert_eq!(std::fs::read_to_string(format!("{app}/Paint")).unwrap(), "1.0".repeat(50_000));
    assert_eq!(std::fs::metadata(format!("{app}/Paint")).unwrap().permissions().mode() & 0o111, 0o111);
    assert_eq!(std::fs::read(format!("{app}/Data/empty")).unwrap(), b"");
    std::fs::write(format!("{app}/leftover"), "x").unwrap();
    let ready = p.check(&paint("1.10")).unwrap();
    assert_eq!((ready.installed.as_deref(), ready.change()), (Some("1.0"), Some(std::cmp::Ordering::Less)));
    ready.install(&mut |_| true).unwrap();
    assert_eq!(p.state(), ["Paint.app 1.10"]);
    assert!(!std::path::Path::new(&format!("{app}/leftover")).exists());
    assert!(p.install(&paint("1.9")).unwrap_err().contains("newer version"));
    p.install(&paint("1.10")).unwrap();
    install::remove(&app).unwrap();
    assert_eq!(p.state(), [""; 0]);
    drop(ready);
    assert_eq!(fs::open_files(), 0);
}
#[test]
fn leaves_other_applications_alone() {
    let p = Place::new("others");
    let other = |name: &str, id: &str| {
        std::fs::create_dir_all(format!("{}/{name}.app", p.apps())).unwrap();
        std::fs::write(format!("{}/{name}.app/Info.conf", p.apps()), format!("name=x\n id = {id}\n")).unwrap();
    };
    other("paint", "org.example.paint");
    assert!(p.install(&paint("1.0")).unwrap_err().contains("this name"));
    assert!(install::remove(&format!("{}/paint.app", p.apps())).is_err());
    std::fs::remove_dir_all(format!("{}/paint.app", p.apps())).unwrap();
    other("Drawing", "org.example.paint");
    assert!(p.install(&paint("1.0")).unwrap_err().contains("another name"));
    other("Drawing", "org.Example.PAINT");
    assert!(p.install(&paint("1.0")).unwrap_err().contains("another name"));
    other("Drawing", "org.example.drawing");
    other("Folder/Inside", "org.example.paint");
    assert!(p.install(&paint("1.0")).unwrap_err().contains("another name"));
    std::fs::remove_dir_all(format!("{}/Folder", p.apps())).unwrap();
    p.install(&paint("1.0")).unwrap();
    assert!(p.install(&package("Paint", "2.0", "org.example.other", "org.example.other")).unwrap_err().contains("this name"));
    assert!(p.install(&package("New", "1.0", "org.example.new", "org.example.drawing")).unwrap_err().contains("description"));
    assert_eq!(p.state(), ["Drawing.app ?", "Paint.app 1.0"]);
}
#[test]
fn names_the_fault_without_a_list_of_publishers() {
    let p = Place::new("list");
    let path = format!("{}/p.anypkg", p.0);
    let why = |file: &[u8]| {
        std::fs::write(&path, file).unwrap();
        install::check(&path, &p.apps(), &install::trusted().unwrap(), &HERE, &mut |_| true).err().unwrap()
    };
    assert!(why(b"no package").contains("not a package"));
    let mut file = paint("1.0");
    file.pop();
    assert!(why(&file).contains("damaged"));
    assert!(why(&paint("1.0")).contains("does not know the publisher"));
}

#[test]
fn stops_without_a_trace() {
    let p = Place::new("stops");
    fs::FREE.set(1000);
    assert!(p.install(&paint("1.0")).unwrap_err().contains("free space"));
    fs::FREE.set(u64::MAX);
    let ready = p.check(&paint("1.0")).unwrap();
    assert!(ready.install(&mut |done| done < 1000).unwrap_err().contains("cancelled"));
    fs::ROT.set(true);
    assert!(ready.install(&mut |_| true).unwrap_err().contains("written"));
    assert_eq!(p.state(), [""; 0]);
    // The package changes between the check and the installation.
    let mut file = paint("1.0");
    *file.last_mut().unwrap() ^= 1;
    std::fs::write(format!("{}/p.anypkg", p.0), &file).unwrap();
    ready.install(&mut |_| true).unwrap_err();
    assert_eq!(p.state(), [""; 0]);
}
#[test]
fn survives_every_interruption() {
    for update in [false, true] {
        for power in [false, true] {
            for step in 0.. {
                let at = format!("update {update}, power failure {power}, step {step}");
                let p = Place::new(&at.replace([' ', ','], "-"));
                if update { p.install(&paint("1.0")).unwrap(); }
                let before = p.state();
                let ready = p.check(&paint("2.0")).unwrap();
                fs::BREAK.set((Some(step), power));
                let result = ready.install(&mut |_| true);
                let done = matches!(fs::BREAK.take().0, Some(1..));
                // Only what could not be deleted may be left for the next start.
                let named = p.state().iter().filter(|n| !n.starts_with('.')).cloned().collect::<Vec<_>>();
                if !power { assert_eq!(named, if result.is_ok() { vec!["Paint.app 2.0".into()] } else { before.clone() }, "{at}"); }
                install::recover(&p.apps());
                assert!(p.state() == before || p.state() == ["Paint.app 2.0"], "{at}: {:?}", p.state());
                assert!(!install::recover(&p.apps()), "{at}");
                if done {
                    assert!(step > 10 && result.is_ok());
                    break;
                }
            }
        }
    }
}
