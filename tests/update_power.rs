//! The power fails after every single step of an update, and again after every
//! step of the recovery. The system is then completely old or completely new.
#![allow(dead_code)]
extern crate alloc;
extern crate self as anyos_std;
extern crate self as libtls;
extern crate self as libupdate;

#[path = "../libs/libtls/src/crypto/sha256.rs"]
pub mod sha256;
pub mod crypto {
    pub use crate::sha256;
}
#[path = "../libs/libupdate/src/journal.rs"]
mod journal;
#[path = "../libs/libupdate/src/loader.rs"]
mod loader;
#[path = "../libs/libupdate/src/manifest.rs"]
mod manifest;
#[path = "../libs/libupdate/src/replacement.rs"]
mod replacement;
#[path = "../bin/sysupdate/src/retired.rs"]
mod retired;
type Result<T> = core::result::Result<T, &'static str>;
#[macro_export]
macro_rules! log_info {
    ($($a:tt)*) => { let _ = format!($($a)*); };
}
#[macro_export]
macro_rules! log_warn {
    ($($a:tt)*) => { let _ = format!($($a)*); };
}
pub mod sys {
    pub fn uptime_ms() -> u32 {
        0
    }
}

use journal::{Outcome, Place};
use manifest::FileEntry;
use replacement::{announce, prepare, publish, Change};
use std::{cell::RefCell, collections::BTreeMap};

/// The content of a folder is `None`. A link starts with `LINK`.
type Disk = BTreeMap<String, Option<Vec<u8>>>;
const LINK: &[u8] = b"link to ";
#[derive(Default)]
struct State {
    disk: Disk,
    /// Changes until the power fails
    left: Option<u32>,
    /// This name can not be replaced.
    stuck: Option<&'static str>,
}
thread_local!(static STATE: RefCell<State> = RefCell::default());
struct PowerFailure;

fn change<T>(f: impl FnOnce(&mut Disk) -> T) -> T {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if let Some(left) = &mut s.left {
            if *left == 0 {
                drop(s);
                std::panic::resume_unwind(Box::new(PowerFailure));
            }
            *left -= 1;
        }
        f(&mut s.disk)
    })
}
fn disk() -> Disk {
    STATE.with(|s| s.borrow().disk.clone())
}

pub mod error {
    pub enum Error {
        NotFound,
    }
}
pub mod fs {
    use super::*;
    use core::result::Result;
    pub use std::io::{Read, Write};
    pub struct File {
        path: String,
        data: std::io::Cursor<Vec<u8>>,
        new: bool,
    }
    impl File {
        pub fn open(path: &str) -> Result<Self, ()> {
            let data = disk().get(path).cloned().flatten().ok_or(())?;
            Ok(Self { path: path.into(), data: std::io::Cursor::new(data), new: false })
        }
        pub fn create(path: &str) -> Result<Self, ()> {
            change(|disk| disk.insert(path.into(), Some(Vec::new())));
            Ok(Self { path: path.into(), data: Default::default(), new: true })
        }
        pub fn fd(&self) -> u32 {
            if self.new {
                change(|disk| disk.insert(self.path.clone(), Some(self.data.get_ref().clone())));
            }
            0
        }
    }
    impl Read for File {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            self.data.read(b)
        }
    }
    impl Write for File {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.data.write(b)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    /// Every file of the new release has this content.
    pub fn read(_: u32, b: &mut [u8]) -> u32 {
        b.fill(2);
        b.len() as u32
    }
    pub fn lseek(_: u32, n: i32, _: i32) -> u32 {
        n as u32
    }
    pub fn read_to_string(path: &str) -> Result<String, ()> {
        String::from_utf8(disk().get(path).cloned().flatten().ok_or(())?).map_err(|_| ())
    }
    pub fn lstat_result(path: &str, stat: &mut [u32; 7]) -> Result<u32, error::Error> {
        match disk().get(path).ok_or(error::Error::NotFound)? {
            Some(data) => {
                stat[1] = data.len() as u32;
                stat[2] = data.starts_with(LINK) as u32;
            }
            None => stat[0] = 1,
        }
        Ok(0)
    }
    pub fn readlink(path: &str, target: &mut [u8]) -> u32 {
        let data = disk().get(path).cloned().flatten().unwrap_or_default();
        let Some(data) = data.strip_prefix(LINK) else { return u32::MAX };
        let len = data.len().min(target.len());
        target[..len].copy_from_slice(&data[..len]);
        len as u32
    }
    pub fn read_to_vec(path: &str) -> Result<Vec<u8>, ()> {
        disk().get(path).cloned().flatten().ok_or(())
    }
    pub struct StatFs {
        pub free_bytes: u64,
    }
    /// The boot volume is full as soon as there are three loaders.
    pub fn statfs(_: &str) -> Option<StatFs> {
        let loaders = disk().keys().filter(|name| name.starts_with("/boot/EFI/BOOT/")).count();
        Some(StatFs { free_bytes: if loaders < 2 { 1 << 20 } else { 0 } })
    }
    pub fn write_bytes(path: &str, data: &[u8]) -> Result<(), ()> {
        change(|disk| disk.insert(path.into(), Some(data.into())));
        Ok(())
    }
    pub fn read_dir(path: &str) -> Result<std::vec::IntoIter<String>, ()> {
        let inside = format!("{path}/");
        Ok(disk().into_keys().filter(|name| name.starts_with(&inside)).collect::<Vec<_>>().into_iter())
    }
    pub fn fsync(_: i32) -> bool {
        true
    }
    pub fn sync() {}
    pub fn chmod(_: &str, _: u16) -> u32 {
        0
    }
    pub fn mkdir(path: &str) -> u32 {
        change(|disk| disk.insert(path.into(), None));
        0
    }
    pub fn unlink(path: &str) -> u32 {
        // The boot volume never removes a file that it starts from.
        assert!(path != KERNEL && !path.ends_with("BOOTX64.EFI"));
        change(|disk| disk.remove(path).is_none() as u32)
    }
    pub fn rename(old: &str, new: &str) -> u32 {
        if STATE.with(|s| s.borrow().stuck == Some(new)) && old.ends_with("new") {
            return 1;
        }
        change(|disk| {
            let swap = new.starts_with("/esp") || new.starts_with("/boot/EFI");
            if new.starts_with("/boot") && !swap && disk.contains_key(new) {
                return 1;
            }
            let Some(data) = disk.remove(old) else { return 1 };
            let previous = disk.insert(new.into(), data);
            if let Some(previous) = previous.filter(|_| swap) {
                // Both names change in one sector.
                assert!(disk.insert(old.rsplit_once('.').unwrap().0.to_string() + ".bak", previous).is_none());
            }
            0
        })
    }
}

const KERNEL: &str = "/boot/System/kernel.bin";
const NAMES: [&str; 4] = ["/Libraries/a.so", "/System/new", "/System/init", KERNEL];
const RUNNING: Place = Place { root: "", boot: "/boot" };
const DISC: Place = Place { root: "/disk", boot: "/esp" };

fn paths(place: Place) -> Vec<String> {
    let mut names: Vec<String> = NAMES
        .iter()
        .map(|n| match n.strip_prefix("/boot") {
            Some(rest) => format!("{}{rest}", place.boot),
            None => format!("{}{n}", place.root),
        })
        .collect();
    if place.root != "" {
        names.insert(3, "/esp/EFI/BOOT/BOOTX64.EFI".into());
    }
    names
}

fn old_system(place: Place) {
    let mut disk = Disk::new();
    for folder in ["/System", "/Libraries"] {
        disk.insert(format!("{}{folder}", place.root), None);
    }
    for path in paths(place).into_iter().filter(|p| !p.ends_with("/new")) {
        disk.insert(path, Some(vec![1; 8]));
    }
    STATE.with(|s| *s.borrow_mut() = State { disk, ..State::default() });
}

fn update(place: Place) -> Result<()> {
    let mut hash = sha256::Sha256::new();
    hash.update(&[2; 8]);
    let file = FileEntry { path: "", size: 8, hash: hash.finalize(), offset: 0 };
    let paths = paths(place);
    let changes: Vec<_> = paths
        .iter()
        .map(|target| {
            let boot = target.starts_with(place.boot);
            let name = target.strip_suffix(".bin").or(target.strip_suffix(".EFI")).unwrap_or(target);
            let (temp, backup) = if boot { (".new", ".bak") } else { (".au-new", ".au-old") };
            Change {
                file: &file,
                target,
                temp: format!("{name}{temp}"),
                backup: format!("{name}{backup}"),
                existed: !target.ends_with("/new"),
                mode: 0,
                boot,
                atomic_swap: boot && place.root != "",
            }
        })
        .collect();
    fs::mkdir(&format!("{}/System/.sysupdate", place.root));
    announce(place, &changes)?;
    fs::File::create(&format!("{}/System/.sysupdate/transfer", place.root)).map_err(|_| "transfer")?;
    let source = fs::File::open(&paths[0]).map_err(|_| "source")?;
    for c in &changes {
        prepare(c, &source, &mut [0; 64], 0, c.target.len())?;
    }
    let result = publish(place, &changes);
    if result != Err("recovery") {
        for c in &changes {
            fs::unlink(&c.temp);
        }
        journal::finish(place)?;
    }
    result
}

/// Runs until the power fails after `steps` changes. `None`: it did not.
fn cut<T>(steps: u32, f: impl FnOnce() -> T) -> Option<T> {
    STATE.with(|s| s.borrow_mut().left = Some(steps));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    STATE.with(|s| s.borrow_mut().left = None);
    match result {
        Ok(result) => Some(result),
        Err(why) if why.is::<PowerFailure>() => None,
        Err(why) => std::panic::resume_unwind(why),
    }
}

/// 1 or 2, the release that all files come from
fn release(place: Place, step: &str) -> u8 {
    let disk = disk();
    let paths = paths(place);
    let version = disk[&paths[0]].as_ref().unwrap()[0];
    for path in &paths {
        let expected = (version == 2 || !path.ends_with("/new")).then(|| vec![version; 8]);
        assert_eq!(disk.get(path).cloned().flatten(), expected, "{path} {step}");
    }
    let rest: Vec<_> = disk
        .keys()
        .filter(|name| !paths.contains(name) && !name.ends_with("/System") && !name.ends_with("/Libraries"))
        .filter(|name| !name.ends_with(".bak"))
        .collect();
    assert!(rest.is_empty(), "{rest:?} {step}");
    version
}

fn every_step(place: Place, stuck: Option<&'static str>) -> Vec<u8> {
    let mut releases = Vec::new();
    for first in 0.. {
        for second in 0.. {
            old_system(place);
            STATE.with(|s| s.borrow_mut().stuck = stuck);
            let done = cut(first, || update(place)).is_some();
            STATE.with(|s| s.borrow_mut().stuck = None);
            if done {
                release(place, "without a power failure");
                return releases;
            }
            let step = format!("after {first} and {second} steps");
            let system = || paths(place).iter().map(|p| disk().get(p).cloned()).collect::<Vec<_>>();
            let before = system();
            let outcome = cut(second, || journal::recover(place).unwrap());
            if outcome.is_none() {
                journal::recover(place).unwrap();
            }
            let version = release(place, &step);
            assert!(!journal::pending(place));
            if let Some(outcome) = outcome {
                // What has changed needs another start.
                assert!(system() == before || outcome == Outcome::Changed, "{step}");
                releases.push(version);
                break;
            }
        }
    }
    unreachable!()
}

#[test]
fn the_running_system_is_never_a_mixture() {
    let releases = every_step(RUNNING, None);
    assert!(releases.starts_with(&[1]) && releases.ends_with(&[2]), "{releases:?}");
    assert!(releases.windows(2).all(|two| two[0] <= two[1]), "{releases:?}");
}

#[test]
fn the_installer_never_leaves_a_mixture() {
    let releases = every_step(DISC, None);
    assert!(releases.starts_with(&[1]) && releases.ends_with(&[2]), "{releases:?}");
}

#[test]
fn a_failed_exchange_is_taken_back() {
    old_system(RUNNING);
    STATE.with(|s| s.borrow_mut().stuck = Some("/System/init"));
    assert_eq!(update(RUNNING), Err("install"));
    assert_eq!(release(RUNNING, ""), 1);
}

#[test]
fn a_lock_of_an_older_release_does_not_stay() {
    old_system(RUNNING);
    let before = disk();
    fs::mkdir("/System/.sysupdate");
    let _ = fs::File::create("/System/.sysupdate/transfer");
    assert_eq!(journal::recover(RUNNING), Ok(Outcome::Dropped));
    assert_eq!(disk(), before);
    assert_eq!(journal::recover(RUNNING), Ok(Outcome::Nothing));
}

#[test]
fn a_journal_of_the_installer_is_finished_by_the_running_system() {
    old_system(RUNNING);
    let loader = "/boot/EFI/BOOT/BOOTX64.EFI";
    let init = ("/System/init", "/System/init.au-new", "/System/init.au-old", true);
    let entries = [init, (loader, "/boot/EFI/BOOT/bootx64.new", "/boot/EFI/BOOT/bootx64.bak", true)];
    change(|disk| {
        disk.insert("/System/.sysupdate".into(), None);
        disk.insert(loader.into(), Some(vec![1; 8]));
        disk.insert(entries[0].1.into(), Some(vec![2; 8]));
        disk.insert(entries[1].1.into(), Some(vec![2; 8]));
    });
    journal::begin(RUNNING, entries.into_iter()).unwrap();
    journal::ready(RUNNING).unwrap();
    assert_eq!(journal::recover(RUNNING), Ok(Outcome::Changed));
    assert_eq!(disk()["/System/init"], Some(vec![2; 8]));
    assert_eq!(disk()[loader], Some(vec![1; 8]));
}

const LOADER: [&str; 3] =
    ["/boot/EFI/BOOT/BOOTX64.EFI", "/boot/EFI/BOOT/bootx64.new", "/boot/EFI/BOOT/bootx64.bak"];

/// The smallest file that counts as an EFI program
fn program(release: u8) -> Vec<u8> {
    let mut data = vec![release; 200];
    data[..2].copy_from_slice(b"MZ");
    data[60..64].copy_from_slice(&64u32.to_le_bytes());
    data[64..70].copy_from_slice(b"PE\0\0\x64\x86");
    data[156..158].copy_from_slice(&10u16.to_le_bytes());
    data
}

fn with_loaders(active: Vec<u8>, stored: Option<Vec<u8>>) {
    old_system(RUNNING);
    change(|disk| {
        disk.insert(LOADER[0].into(), Some(active));
        disk.insert(LOADER[2].into(), Some(program(0)));
        if let Some(stored) = stored {
            disk.insert(loader::STORED.into(), Some(stored));
        }
    });
}

#[test]
fn the_computer_always_has_a_complete_boot_loader() {
    for first in 0.. {
        for second in 0.. {
            with_loaders(program(1), Some(program(2)));
            let done = cut(first, loader::refresh);
            let active = || disk()[LOADER[0]].clone().unwrap();
            assert!(active() == program(1) || active() == program(2), "after {first} steps");
            if let Some(result) = done {
                assert_eq!(result, Ok(true));
                assert_eq!(disk()[LOADER[2]], Some(program(1)), "the former one stays as backup");
                assert!(first > 3 && !disk().contains_key(LOADER[1]));
                return;
            }
            let again = cut(second, loader::refresh);
            assert!(active() == program(1) || active() == program(2), "after {first} and {second} steps");
            loader::refresh().unwrap();
            assert_eq!(active(), program(2));
            assert!(!disk().contains_key(LOADER[1]));
            assert_eq!(loader::refresh(), Ok(false));
            if again.is_some() {
                break;
            }
        }
    }
}

#[test]
fn only_a_boot_loader_replaces_the_boot_loader() {
    let mut other_processor = program(2);
    other_processor[68] = 0;
    let mut window_program = program(2);
    window_program[156] = 2;
    for stored in [vec![], vec![0; 200], b"MZ".to_vec(), program(2)[..100].to_vec(), other_processor, window_program] {
        with_loaders(program(1), Some(stored));
        let before = disk();
        assert!(loader::refresh().is_err());
        assert_eq!(disk(), before);
    }
    // Nothing to do: the same one, none stored, a computer without our boot volume
    with_loaders(program(1), Some(program(1)));
    assert_eq!(loader::refresh(), Ok(false));
    with_loaders(program(1), None);
    assert_eq!(loader::refresh(), Ok(false));
    old_system(RUNNING);
    change(|disk| disk.insert(loader::STORED.into(), Some(program(2))));
    assert_eq!(loader::refresh(), Ok(false));
}

/// Files of earlier releases: the first two go, the others are not in the list
/// or no longer what the release had installed.
fn with_earlier_files() -> (Disk, Disk) {
    let line = |data: &[u8], path: &str| {
        let mut hash = sha256::Sha256::new();
        hash.update(data);
        let hash: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        format!("{hash}\t{}\t{path}\n", data.len())
    };
    let list = ["# Files of earlier releases\n".to_string()]
        .into_iter()
        .chain([
            line(b"one", "/Applications/Old.app/Old"),
            line(b"first", "/System/sbin/old"),
            line(b"second", "/System/sbin/old"),
            line(b"gone long ago", "/System/sbin/older"),
            line(b"release", "/System/share/changed"),
            line(b"compiler", "/System/bin/crust"),
            line(b"builder", "/System/bin/ccargo"),
        ])
        .collect::<String>();
    let mut after = Disk::new();
    for folder in ["/System", "/System/sbin", "/System/share", "/System/bin", "/Applications"] {
        after.insert(folder.into(), None);
    }
    after.insert("/System/retired-files".into(), Some(list.into()));
    after.insert("/System/share/changed".into(), Some(b"my text".to_vec()));
    after.insert("/System/sbin/mine".into(), Some(b"second".to_vec()));
    // A changed program keeps its link. Somebody else uses the other name.
    after.insert("/System/bin/ccargo".into(), Some(b"my builder".to_vec()));
    after.insert("/System/bin/cargo".into(), Some([LINK, b"ccargo"].concat()));
    after.insert("/System/bin/anyrc".into(), Some([LINK, b"ls"].concat()));
    let mut before = after.clone();
    before.insert("/System/bin/crust".into(), Some(b"compiler".to_vec()));
    before.insert("/System/bin/rustc".into(), Some([LINK, b"crust"].concat()));
    before.insert("/Applications/Old.app".into(), None);
    before.insert("/Applications/Old.app/Old".into(), Some(b"one".to_vec()));
    before.insert("/System/sbin/old".into(), Some(b"second".to_vec()));
    (before, after)
}

fn without_mark() -> Disk {
    let mut disk = disk();
    assert!(disk.remove("/System/.retired-files").is_some());
    disk
}

#[test]
fn files_of_earlier_releases_go_although_the_power_fails() {
    let (before, after) = with_earlier_files();
    for steps in 0.. {
        STATE.with(|s| *s.borrow_mut() = State { disk: before.clone(), ..State::default() });
        let done = cut(steps, retired::remove).is_some();
        journal::recover(RUNNING).unwrap();
        retired::remove().unwrap();
        assert_eq!(without_mark(), after, "after {steps} steps");
        if done {
            assert!(steps > 4);
            return;
        }
    }
}

#[test]
fn files_of_earlier_releases_are_looked_for_once() {
    let (before, after) = with_earlier_files();
    STATE.with(|s| s.borrow_mut().disk = before.clone());
    // An update that is not finished comes first.
    fs::mkdir("/System/.sysupdate");
    assert_eq!(retired::remove(), Err("busy"));
    fs::unlink("/System/.sysupdate");
    assert_eq!(disk(), before);
    retired::remove().unwrap();
    assert_eq!(without_mark(), after);
    // Put back by somebody: this list does not take it away again.
    change(|disk| disk.insert("/System/sbin/old".into(), Some(b"second".to_vec())));
    assert_eq!(cut(0, retired::remove), Some(Ok(())));
}

#[test]
fn a_link_in_place_of_an_earlier_program_stays() {
    let (_, mut after) = with_earlier_files();
    after.insert("/System/bin/ccargo".into(), Some([LINK, b"ls"].concat()));
    STATE.with(|s| s.borrow_mut().disk = after.clone());
    retired::remove().unwrap();
    assert_eq!(without_mark(), after);
}
