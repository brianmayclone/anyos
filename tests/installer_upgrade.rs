//! ANYOS_VERSION=0.4.3218 rustc --edition 2021 --test tests/installer_upgrade.rs -o /tmp/upgrade-test
//! Exercise the real offline installer and shared update engine against a
//! private in-memory filesystem. No host files, devices, or installer images.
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
pub mod journal;
#[path = "../libs/libupdate/src/manifest.rs"]
pub mod manifest;
#[path = "../libs/libupdate/src/replacement.rs"]
pub mod replacement;
#[path = "../apps/installer/src/target.rs"]
mod target;
#[path = "../apps/installer/src/upgrade.rs"]
mod upgrade;

use std::{cell::RefCell, collections::BTreeMap};
use target::{DiskEntry, Installed};
const OLD: &str = "0.4.3100";
const NEW: &str = env!("ANYOS_VERSION");
const ROOT: &str = "/mnt/target";
const EFI: &str = "/mnt/updateesp/EFI/BOOT/BOOTX64.EFI";
const KERNEL: &str = "/mnt/updateesp/System/kernel.bin";
const PLAN: &str = "/install/update.manifest";
const FILES: [&str; 8] = [
    "/Libraries/libanyui.so",
    "/System/Boot/bootx64.efi",
    "/System/bin/confd",
    "/System/compositor/compositor",
    "/System/init",
    "/System/login",
    "/System/version",
    "/System/krnl64",
];

#[derive(Default)]
struct State {
    files: BTreeMap<String, Vec<u8>>,
    dirs: Vec<String>,
    mounts: Vec<String>,
    target: Option<DiskEntry>,
    failure: Option<&'static str>,
    free: u64,
    fd: String,
    fsync_failure: bool,
    after_swap: Option<&'static str>,
    ambiguous: bool,
    rollback_failure: bool,
}
thread_local! {static STATE:RefCell<State>=RefCell::default();}
fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    STATE.with(|v| f(&mut v.borrow_mut()))
}
mod helpers {
    pub fn detect_upgrades() -> Vec<super::DiskEntry> {
        super::with(|s| s.target.clone().into_iter().collect())
    }
}
pub mod error {
    pub enum Error {
        NotFound,
    }
}
pub mod fs {
    use super::*;
    pub use std::io::{Read, Write};
    pub struct File {
        path: String,
        cursor: std::io::Cursor<Vec<u8>>,
        write: bool,
    }
    impl File {
        pub fn open(path: &str) -> Result<Self, ()> {
            Ok(Self {
                path: path.into(),
                cursor: std::io::Cursor::new(read_to_vec(path)?),
                write: false,
            })
        }
        pub fn create(path: &str) -> Result<Self, ()> {
            assert!(path.starts_with("/mnt/"));
            Ok(Self {
                path: path.into(),
                cursor: std::io::Cursor::new(Vec::new()),
                write: true,
            })
        }
        pub fn fd(&self) -> u32 {
            with(|s| s.fd = self.path.clone());
            if self.write {
                2
            } else {
                1
            }
        }
    }
    impl Drop for File {
        fn drop(&mut self) {
            if self.write {
                with(|s| {
                    s.files
                        .insert(self.path.clone(), self.cursor.get_ref().clone())
                });
            }
        }
    }
    impl Read for File {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            self.cursor.read(b)
        }
    }
    impl Write for File {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.cursor.write(b)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    pub fn lseek(_: u32, n: i32, _: i32) -> u32 {
        assert_eq!(n, 0);
        0
    }
    pub fn fsync(fd: i32) -> bool {
        assert_eq!(fd, 2);
        with(|s| !s.fsync_failure)
    }
    pub fn read(fd: u32, b: &mut [u8]) -> u32 {
        assert_eq!(fd, 1);
        let v = with(|s| s.files[&s.fd].clone());
        assert_eq!(v.len(), b.len());
        b.copy_from_slice(&v);
        b.len() as u32
    }
    pub fn read_to_vec(p: &str) -> Result<Vec<u8>, ()> {
        with(|s| s.files.get(p).cloned().ok_or(()))
    }
    pub fn read_to_string(p: &str) -> Result<String, ()> {
        String::from_utf8(read_to_vec(p)?).map_err(|_| ())
    }
    pub fn lstat_result(p: &str, st: &mut [u32; 7]) -> Result<u32, error::Error> {
        with(|s| {
            if let Some(data) = s.files.get(p) {
                st[1] = data.len() as u32;
            } else if s.dirs.iter().any(|d| d == p) {
                st[0] = 1;
            } else {
                return Err(error::Error::NotFound);
            }
            Ok(0)
        })
    }
    pub fn mount(p: &str, _: &str, _: u32) -> u32 {
        with(|s| s.mounts.push(p.into()));
        0
    }
    pub fn umount(p: &str) -> u32 {
        with(|s| assert_eq!(s.mounts.pop().as_deref(), Some(p)));
        0
    }
    pub fn mkdir(p: &str) -> u32 {
        with(|s| s.dirs.push(p.into()));
        0
    }
    pub fn chmod(_: &str, _: u16) -> u32 {
        0
    }
    pub fn sync() {}
    pub struct Space {
        pub free_bytes: u64,
    }
    pub fn statfs(_: &str) -> Option<Space> {
        Some(Space {
            free_bytes: with(|s| s.free),
        })
    }
    pub fn unlink(p: &str) -> u32 {
        with(|s| {
            s.files.remove(p);
            s.dirs.retain(|d| d != p);
        });
        0
    }
    pub fn rename(old: &str, new: &str) -> u32 {
        with(|s| {
            if s.failure == Some(new) && old.ends_with(".new") {
                return 1;
            }
            if s.rollback_failure && old.ends_with(".bak") {
                return 1;
            }
            let Some(data) = s.files.remove(old) else {
                return 1;
            };
            if let Some(previous) = s.files.insert(new.into(), data) {
                assert!(matches!(new, EFI | KERNEL));
                let (prefix, _) = old.rsplit_once('.').unwrap();
                s.files.insert(format!("{prefix}.bak"), previous);
                if old.ends_with(".new") && s.after_swap == Some(new) {
                    if s.ambiguous {
                        s.files.insert(old.into(), vec![2; 512]);
                    }
                    return 1;
                }
            }
            0
        })
    }
}

fn setup(uefi: bool) -> DiskEntry {
    let mut hash = sha256::Sha256::new();
    let mut lines = String::new();
    let mut size = 0;
    let mut state = State {
        free: 1 << 30,
        ..Default::default()
    };
    for dir in [
        "/System",
        "/System/etc",
        "/System/bin",
        "/System/Boot",
        "/System/compositor",
        "/Libraries",
        "/Users",
        "/Applications",
    ] {
        state.dirs.push(format!("{ROOT}{dir}"));
    }
    for path in FILES {
        let marker = path == "/System/version";
        let mut old = if marker {
            OLD.as_bytes().to_vec()
        } else {
            vec![1; 512]
        };
        if path == "/Libraries/libanyui.so" {
            old[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
            old[18..20].copy_from_slice(&62u16.to_le_bytes());
        }
        let content = if marker {
            NEW.as_bytes().to_vec()
        } else {
            vec![2; 512]
        };
        let mut h = sha256::Sha256::new();
        h.update(&content);
        let hex: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
        lines += &format!("{}\t{}\t{}\n", hex, content.len(), path);
        size += content.len();
        state.files.insert(path.into(), content);
        state.files.insert(format!("{ROOT}{path}"), old);
    }
    for _ in 0..if uefi { 4 } else { 5 } {
        hash.update(&512u32.to_le_bytes());
        hash.update(&[1; 512]);
    }
    hash.update(&512u32.to_le_bytes());
    hash.update(&state.files["/mnt/target/Libraries/libanyui.so"]);
    for path in [
        "/Users/A/test",
        "/System/users/passwd",
        "/System/settings/config",
        "/System/var/lxe",
        "/System/etc/local",
    ] {
        state.files.insert(format!("{ROOT}{path}"), vec![42]);
    }
    state.files.insert(
        PLAN.into(),
        format!("ANYOS-1\tx86_64\t{NEW}\t{size}\n{lines}").into_bytes(),
    );
    if uefi {
        for p in [EFI, KERNEL] {
            state.files.insert(p.into(), vec![1; 512]);
        }
    }
    let mut d = DiskEntry::from_record(&[0; 64]);
    d.existing = Some(Installed {
        esp: uefi.then_some(1),
        version: Some(OLD.into()),
        identity: hash.finalize(),
        table: 3,
    });
    state.target = Some(d.clone());
    with(|s| *s = state);
    d
}
fn apply(d: &DiskEntry) -> Result<(), &'static str> {
    let out = upgrade::apply(d, |_| {}, |_| {}, |_| {});
    with(|s| assert!(s.mounts.is_empty()));
    out
}
#[test]
fn upgrade_bios_and_uefi_preserves_local_state() {
    for uefi in [true, false] {
        let d = setup(uefi);
        let before = with(|s| s.files.clone());
        apply(&d).unwrap();
        for path in FILES {
            assert_eq!(
                fs::read_to_vec(&format!("{ROOT}{path}")),
                fs::read_to_vec(path)
            );
        }
        for (k, v) in before {
            if v == [42] {
                assert_eq!(fs::read_to_vec(&k).unwrap(), v);
            }
        }
        if uefi {
            for p in [EFI, KERNEL] {
                assert_eq!(fs::read_to_vec(p).unwrap(), [2; 512]);
            }
        }
    }
}
#[test]
fn failure_on_last_esp_swap_rolls_back_root_and_loader() {
    let d = setup(true);
    with(|s| s.failure = Some(KERNEL));
    assert!(apply(&d).is_err());
    for path in [
        EFI,
        KERNEL,
        "/mnt/target/System/init",
        "/mnt/target/System/krnl64",
    ] {
        assert_eq!(fs::read_to_vec(path).unwrap(), [1; 512]);
    }
    assert_eq!(
        fs::read_to_string("/mnt/target/System/version").unwrap(),
        OLD
    );
}
#[test]
fn reject_tampered_source_missing_plan_low_space_and_changed_target() {
    for i in 0..4 {
        let d = setup(true);
        with(|s| match i {
            0 => s.files.get_mut("/System/krnl64").unwrap()[0] ^= 1,
            1 => {
                s.files.remove(PLAN);
            }
            2 => s.free = 1,
            _ => s.target = None,
        });
        let before = with(|s| s.files.clone());
        assert!(apply(&d).is_err());
        with(|s| assert_eq!(s.files, before));
    }
}

#[test]
fn legacy_upgrade_has_no_script_fallback_and_never_uses_an_unfinished_journal() {
    for pending in [false, true] {
        let mut d = setup(true);
        d.existing.as_mut().unwrap().version = None;
        with(|s| {
            s.target = Some(d.clone());
            s.files.remove("/mnt/target/System/version");
            s.files.insert(
                "/install/upgrade.json".into(),
                b"invalid legacy file".to_vec(),
            );
            if pending {
                s.dirs.push("/mnt/target/.anyos-upgrade".into());
                s.files.insert(
                    "/mnt/target/.anyos-upgrade/pending".into(),
                    b"pending".to_vec(),
                );
            }
        });
        let result = apply(&d);
        assert_eq!(result.is_err(), pending);
        assert_eq!(
            fs::read_to_string("/mnt/target/System/version")
                .ok()
                .as_deref(),
            (!pending).then_some(NEW)
        );
    }
}

#[test]
fn a_newer_installed_release_is_never_downgraded() {
    let mut d = setup(true);
    d.existing.as_mut().unwrap().version = Some("99.0.0".into());
    with(|s| {
        s.target = Some(d.clone());
        s.files
            .insert("/mnt/target/System/version".into(), b"99.0.0".to_vec());
    });
    let before = with(|s| s.files.clone());
    assert_eq!(apply(&d), Err("Cannot downgrade this installation."));
    with(|s| assert_eq!(s.files, before));
}

#[test]
fn incompatible_architecture_stays_untouched() {
    let mut d = setup(true);
    with(|s| {
        let mut hash = sha256::Sha256::new();
        for _ in 0..4 {
            hash.update(&512u32.to_le_bytes());
            hash.update(&[1; 512]);
        }
        let elf = s
            .files
            .get_mut("/mnt/target/Libraries/libanyui.so")
            .unwrap();
        elf[18..20].copy_from_slice(&183u16.to_le_bytes());
        hash.update(&512u32.to_le_bytes());
        hash.update(elf);
        d.existing.as_mut().unwrap().identity = hash.finalize();
        s.target = Some(d.clone());
    });
    let before = with(|s| s.files.clone());
    assert_eq!(
        apply(&d),
        Err("The existing system is not a supported x86-64 installation.")
    );
    with(|s| assert_eq!(s.files, before));
}

#[test]
fn failed_flush_after_atomic_swap_reverts_current_file_too() {
    for active in [EFI, KERNEL] {
        let d = setup(true);
        with(|s| s.after_swap = Some(active));
        assert_eq!(apply(&d), Err("Update cancelled. Previous files restored."));
        for path in [EFI, KERNEL, "/mnt/target/System/init"] {
            assert_eq!(fs::read_to_vec(path).unwrap(), [1; 512]);
        }
        with(|s| assert!(!s.dirs.iter().any(|d| d == "/mnt/target/System/.sysupdate")));
    }
}

#[test]
fn uncertain_or_unwritable_esp_keeps_lock_and_backup() {
    for ambiguous in [true, false] {
        let d = setup(true);
        with(|s| {
            s.after_swap = Some(KERNEL);
            s.ambiguous = ambiguous;
            s.rollback_failure = !ambiguous;
        });
        assert_eq!(
            apply(&d),
            Err("Rollback incomplete. Keep the backup files.")
        );
        with(|s| {
            assert!(s.dirs.iter().any(|d| d == "/mnt/target/System/.sysupdate"));
            assert_eq!(s.files["/mnt/updateesp/System/kernel.bak"], [1; 512]);
        });
    }
}

#[test]
fn fsync_failure_during_staging_does_not_publish_any_files() {
    let d = setup(true);
    with(|s| s.fsync_failure = true);
    let before = with(|s| s.files.clone());
    assert!(apply(&d).is_err());
    with(|s| assert_eq!(s.files, before));
}

#[test]
fn leftovers_of_an_interrupted_update_do_not_block_the_next_one() {
    for (target, leftover) in [
        (format!("{ROOT}{}", FILES[1]), format!("{ROOT}{}.au-old", FILES[1])),
        (format!("{ROOT}{}", FILES[1]), format!("{ROOT}{}.au-new", FILES[1])),
        (KERNEL.into(), "/mnt/updateesp/System/kernel.new".into()),
        (EFI.into(), "/mnt/updateesp/EFI/BOOT/bootx64.new".into()),
    ] {
        let d = setup(true);
        with(|s| {
            let content = if target.starts_with(ROOT) {
                s.files[FILES[1]].clone()
            } else {
                vec![2; 512]
            };
            s.files.insert(target, content);
            s.files.insert(leftover.clone(), vec![42]);
        });
        assert_eq!(apply(&d), Ok(()));
        with(|s| assert!(!s.files.contains_key(&leftover)));
    }
}

#[test]
fn published_names_keep_their_case() {
    let release: Vec<String> = ["/Applications/anyOS Studio.app/anyOS Studio", "/Applications/AVM.app/AVM"]
        .map(String::from)
        .into();
    let name = |path| upgrade::published_name(&release, path);
    assert_eq!(name("/Applications/ANYOS STUDIO.APP"), Some("anyOS Studio.app"));
    assert_eq!(name("/Applications/avm.app/avm"), Some("AVM"));
    assert_eq!(name("/Applications/anyOS"), None);
    assert_eq!(name("/Applications/AVM.app/Info.conf"), None);
}
